//! Zero-allocation `#![no_std]` transport reassembly for NMEA2000 Fast-Packet
//! and J1939 Transport Protocol (`TP.CM` / `TP.DT`).

use crate::can::{new_id, ApiId, Frame, Id};
use crate::error::Error;
use crate::pgn;

/// Maximum payload size of an NMEA2000 Fast-Packet message (6 + 31 * 7 bytes).
pub const FAST_PACKET_MAX_LEN: usize = 223;

/// Return `true` if `pgn` uses the NMEA2000 Fast-Packet transport protocol.
pub const fn is_fast_packet_pgn(pgn: u32) -> bool {
    matches!(
        pgn,
        126208
            | 126464
            | 126996
            | 126998
            | 127489
            | 127506
            | 128275
            | 129029
            | 129038
            | 129039
            | 129040
            | 129041
            | 129284
            | 129285
            | 129540
            | 129794
            | 129809
            | 129810
            | 130074
            | 130577
    )
}

/// Completed NMEA2000 Fast-Packet PDU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FastPacketMessage {
    pub id: ApiId,
    pub pgn: u32,
    pub source: u8,
    pub data: heapless::Vec<u8, FAST_PACKET_MAX_LEN>,
}

#[derive(Clone)]
struct FastPacketSlot {
    active: bool,
    source: u8,
    pgn: u32,
    seq: u8,
    expected_frame_idx: u8,
    total_len: usize,
    last_update_ms: u64,
    id: ApiId,
    buf: heapless::Vec<u8, FAST_PACKET_MAX_LEN>,
}

impl FastPacketSlot {
    const fn empty() -> Self {
        Self {
            active: false,
            source: 0,
            pgn: 0,
            seq: 0,
            expected_frame_idx: 0,
            total_len: 0,
            last_update_ms: 0,
            // Safety: 0 is a valid 29-bit extended CAN ID.
            id: match ApiId::new(0) {
                Some(id) => id,
                None => unreachable!(),
            },
            buf: heapless::Vec::new(),
        }
    }
}

/// Fixed-slot, zero-allocation NMEA2000 Fast-Packet reassembler.
pub struct FastPacketReassembler<const SLOTS: usize> {
    slots: [FastPacketSlot; SLOTS],
    timeout_ms: u64,
}

impl<const SLOTS: usize> FastPacketReassembler<SLOTS> {
    /// Create a new Fast-Packet reassembler with per-session inactivity timeout `timeout_ms`.
    pub const fn new(timeout_ms: u64) -> Self {
        const EMPTY: FastPacketSlot = FastPacketSlot::empty();
        Self {
            slots: [EMPTY; SLOTS],
            timeout_ms,
        }
    }

    /// Count currently active in-progress Fast-Packet sessions.
    pub fn active_sessions(&self) -> usize {
        self.slots.iter().filter(|s| s.active).count()
    }

    /// Expire stale sessions older than `timeout_ms`.
    pub fn cleanup_expired(&mut self, now_ms: u64) {
        for slot in &mut self.slots {
            if slot.active && now_ms.saturating_sub(slot.last_update_ms) > self.timeout_ms {
                slot.active = false;
                slot.buf.clear();
            }
        }
    }

    /// Feed a CAN frame belonging to a Fast-Packet PGN; returns `Some` when complete.
    pub fn process_frame(
        &mut self,
        id: ApiId,
        data: &[u8],
        now_ms: u64,
    ) -> Option<FastPacketMessage> {
        self.cleanup_expired(now_ms);
        if data.len() < 2 {
            return None;
        }

        let seq = data[0] >> 5;
        let frame_idx = data[0] & 0x1F;
        let source = id.source();
        let pgn = id.pgn();

        if frame_idx == 0 {
            let total_len = data[1] as usize;
            if total_len == 0 || total_len > FAST_PACKET_MAX_LEN {
                return None;
            }
            let payload_chunk = &data[2..data.len().min(8)];
            if total_len <= payload_chunk.len() {
                let mut out = heapless::Vec::new();
                let _ = out.extend_from_slice(&payload_chunk[..total_len]);
                return Some(FastPacketMessage {
                    id,
                    pgn,
                    source,
                    data: out,
                });
            }

            // Reuse existing (source, pgn) slot, or take an inactive slot, or evict oldest.
            let slot_idx = self
                .slots
                .iter()
                .position(|s| s.active && s.source == source && s.pgn == pgn)
                .or_else(|| self.slots.iter().position(|s| !s.active))
                .or_else(|| {
                    self.slots
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, s)| s.last_update_ms)
                        .map(|(i, _)| i)
                })?;

            let slot = &mut self.slots[slot_idx];
            slot.active = true;
            slot.source = source;
            slot.pgn = pgn;
            slot.seq = seq;
            slot.expected_frame_idx = 1;
            slot.total_len = total_len;
            slot.last_update_ms = now_ms;
            slot.id = id;
            slot.buf.clear();
            let _ = slot.buf.extend_from_slice(payload_chunk);
            return None;
        }

        let slot_idx = self
            .slots
            .iter()
            .position(|s| s.active && s.source == source && s.pgn == pgn && s.seq == seq)?;

        let slot = &mut self.slots[slot_idx];
        if frame_idx != slot.expected_frame_idx {
            // Missed or out-of-order frame invalidates the session.
            slot.active = false;
            slot.buf.clear();
            return None;
        }

        let remaining = slot.total_len.saturating_sub(slot.buf.len());
        let chunk_end = (1 + remaining).min(data.len()).min(8);
        if chunk_end > 1 {
            let _ = slot.buf.extend_from_slice(&data[1..chunk_end]);
        }
        slot.expected_frame_idx = slot.expected_frame_idx.wrapping_add(1);
        slot.last_update_ms = now_ms;

        if slot.buf.len() >= slot.total_len {
            let mut out = heapless::Vec::new();
            let _ = out.extend_from_slice(&slot.buf[..slot.total_len]);
            let completed_id = slot.id;
            slot.active = false;
            slot.buf.clear();
            return Some(FastPacketMessage {
                id: completed_id,
                pgn,
                source,
                data: out,
            });
        }

        None
    }
}

/// Segment `payload` into 8-byte NMEA2000 Fast-Packet CAN frames and pass each to `emit`.
pub fn encode_fast_packet<F>(
    pgn: u32,
    source: u8,
    priority: u8,
    seq: u8,
    payload: &[u8],
    mut emit: F,
) -> Result<(), Error>
where
    F: FnMut(Frame),
{
    if payload.is_empty() || payload.len() > FAST_PACKET_MAX_LEN {
        return Err(crate::error::mkerr(
            0xF8,
            crate::error::ErrorCode::NotEnoughBytes,
            line!(),
        ));
    }
    let id = new_id(pgn, source, 0xFF, priority)?;
    let seq_bits = (seq & 0x07) << 5;

    // Frame 0: [seq|0, len, d0..d5]
    let mut f0 = [0xFFu8; 8];
    f0[0] = seq_bits;
    f0[1] = payload.len() as u8;
    let first_n = payload.len().min(6);
    f0[2..2 + first_n].copy_from_slice(&payload[..first_n]);
    emit(Frame::from_slice(id.as_raw(), &f0));

    let mut offset = first_n;
    let mut frame_idx = 1u8;
    while offset < payload.len() {
        let mut fk = [0xFFu8; 8];
        fk[0] = seq_bits | (frame_idx & 0x1F);
        let n = (payload.len() - offset).min(7);
        fk[1..1 + n].copy_from_slice(&payload[offset..offset + n]);
        emit(Frame::from_slice(id.as_raw(), &fk));
        offset += n;
        frame_idx += 1;
    }

    Ok(())
}

/// Completed J1939 Transport Protocol (`TP.CM` + `TP.DT`) message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TpMessage<const MAX_LEN: usize> {
    pub pgn: u32,
    pub source: u8,
    pub dest: u8,
    pub data: heapless::Vec<u8, MAX_LEN>,
}

#[derive(Clone)]
struct TpSlot<const MAX_LEN: usize> {
    active: bool,
    source: u8,
    dest: u8,
    pgn: u32,
    total_len: usize,
    total_packets: u8,
    expected_seq: u8,
    last_update_ms: u64,
    buf: heapless::Vec<u8, MAX_LEN>,
}

impl<const MAX_LEN: usize> TpSlot<MAX_LEN> {
    const fn empty() -> Self {
        Self {
            active: false,
            source: 0,
            dest: 0,
            pgn: 0,
            total_len: 0,
            total_packets: 0,
            expected_seq: 1,
            last_update_ms: 0,
            buf: heapless::Vec::new(),
        }
    }
}

/// Fixed-slot, zero-allocation J1939 Transport Protocol (`BAM` & `RTS/CTS`) reassembler.
pub struct J1939TpReassembler<const SLOTS: usize, const MAX_LEN: usize> {
    slots: [TpSlot<MAX_LEN>; SLOTS],
    timeout_ms: u64,
}

impl<const SLOTS: usize, const MAX_LEN: usize> J1939TpReassembler<SLOTS, MAX_LEN> {
    pub const fn new(timeout_ms: u64) -> Self {
        Self {
            slots: [const { TpSlot::empty() }; SLOTS],
            timeout_ms,
        }
    }

    pub fn active_sessions(&self) -> usize {
        self.slots.iter().filter(|s| s.active).count()
    }

    pub fn cleanup_expired(&mut self, now_ms: u64) {
        for slot in &mut self.slots {
            if slot.active && now_ms.saturating_sub(slot.last_update_ms) > self.timeout_ms {
                slot.active = false;
                slot.buf.clear();
            }
        }
    }

    /// Process a `TP.CM` (`0xEC00`) or `TP.DT` (`0xEB00`) frame.
    pub fn process_frame(
        &mut self,
        id: ApiId,
        data: &[u8],
        now_ms: u64,
    ) -> Option<TpMessage<MAX_LEN>> {
        self.cleanup_expired(now_ms);
        let pgn = id.pgn();
        let source = id.source();
        let dest = id.destination();

        if pgn == pgn::TP_CM {
            if data.len() < 8 {
                return None;
            }
            let ctrl = data[0];
            match ctrl {
                // RTS (0x10) or BAM (0x20)
                0x10 | 0x20 => {
                    let total_len = u16::from_le_bytes([data[1], data[2]]) as usize;
                    let total_packets = data[3];
                    let target_pgn = pgn::decode(&data[5..8]);
                    let session_dest = if ctrl == 0x20 { 0xFF } else { dest };
                    if total_len == 0 || total_len > MAX_LEN || total_packets == 0 {
                        return None;
                    }
                    let slot_idx = self
                        .slots
                        .iter()
                        .position(|s| s.active && s.source == source && s.dest == session_dest)
                        .or_else(|| self.slots.iter().position(|s| !s.active))
                        .or_else(|| {
                            self.slots
                                .iter()
                                .enumerate()
                                .min_by_key(|(_, s)| s.last_update_ms)
                                .map(|(i, _)| i)
                        })?;
                    let slot = &mut self.slots[slot_idx];
                    slot.active = true;
                    slot.source = source;
                    slot.dest = session_dest;
                    slot.pgn = target_pgn;
                    slot.total_len = total_len;
                    slot.total_packets = total_packets;
                    slot.expected_seq = 1;
                    slot.last_update_ms = now_ms;
                    slot.buf.clear();
                    return None;
                }
                // ConnAbort (0xFF)
                0xFF => {
                    let target_pgn = pgn::decode(&data[5..8]);
                    for slot in &mut self.slots {
                        if slot.active
                            && slot.source == source
                            && slot.dest == dest
                            && slot.pgn == target_pgn
                        {
                            slot.active = false;
                            slot.buf.clear();
                        }
                    }
                    return None;
                }
                _ => return None,
            }
        }

        if pgn == pgn::TP_DT {
            if data.len() < 2 {
                return None;
            }
            let seq = data[0];
            if seq == 0 {
                return None;
            }
            let slot_idx = self
                .slots
                .iter()
                .position(|s| s.active && s.source == source && s.dest == dest)?;
            let slot = &mut self.slots[slot_idx];
            if seq != slot.expected_seq {
                slot.active = false;
                slot.buf.clear();
                return None;
            }
            let remaining = slot.total_len.saturating_sub(slot.buf.len());
            let end = (1 + remaining).min(data.len()).min(8);
            if end > 1 {
                let _ = slot.buf.extend_from_slice(&data[1..end]);
            }
            slot.expected_seq = slot.expected_seq.wrapping_add(1);
            slot.last_update_ms = now_ms;

            if slot.buf.len() >= slot.total_len {
                let mut out = heapless::Vec::new();
                let _ = out.extend_from_slice(&slot.buf[..slot.total_len]);
                let completed_pgn = slot.pgn;
                slot.active = false;
                slot.buf.clear();
                return Some(TpMessage {
                    pgn: completed_pgn,
                    source,
                    dest,
                    data: out,
                });
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_packet_round_trip_pgn_127489_and_129029() {
        let mut reasm = FastPacketReassembler::<4>::new(750);

        // 26-byte Engine Dynamic Parameters (PGN 127489)
        let payload_26: [u8; 26] = core::array::from_fn(|i| (i as u8).wrapping_add(0x10));
        let mut frames: heapless::Vec<Frame, 8> = heapless::Vec::new();
        encode_fast_packet(127489, 0x05, 2, 3, &payload_26, |f| {
            let _ = frames.push(f);
        })
        .unwrap();
        assert_eq!(frames.len(), 4); // 6 + 7 + 7 + 6 = 26

        for (idx, f) in frames.iter().enumerate() {
            let res = reasm.process_frame(f.id(), f.data(), 100 + idx as u64 * 10);
            if idx + 1 < frames.len() {
                assert!(res.is_none());
            } else {
                let msg = res.expect("expected completed 127489");
                assert_eq!(msg.pgn, 127489);
                assert_eq!(msg.source, 0x05);
                assert_eq!(msg.data.as_slice(), &payload_26);
            }
        }
        assert_eq!(reasm.active_sessions(), 0);

        // 43-byte GNSS Position (PGN 129029)
        let payload_43: [u8; 43] = core::array::from_fn(|i| (i as u8) ^ 0xA5);
        frames.clear();
        encode_fast_packet(129029, 0x11, 3, 5, &payload_43, |f| {
            let _ = frames.push(f);
        })
        .unwrap();
        assert_eq!(frames.len(), 7); // 6 + 6*7 = 48 >= 43

        let mut completed = None;
        for (idx, f) in frames.iter().enumerate() {
            completed = reasm.process_frame(f.id(), f.data(), 500 + idx as u64);
        }
        let msg = completed.unwrap();
        assert_eq!(msg.pgn, 129029);
        assert_eq!(msg.data.as_slice(), &payload_43);
    }

    #[test]
    fn fast_packet_max_223_bytes_and_short_6_bytes() {
        let mut reasm = FastPacketReassembler::<2>::new(750);

        // Single-frame 6-byte fast packet
        let short = [1u8, 2, 3, 4, 5, 6];
        let mut out = None;
        encode_fast_packet(126996, 0x20, 6, 1, &short, |f| {
            out = reasm.process_frame(f.id(), f.data(), 10);
        })
        .unwrap();
        assert_eq!(out.unwrap().data.as_slice(), &short);
        assert_eq!(reasm.active_sessions(), 0);

        // Max 223-byte payload
        let max_payload: [u8; 223] = core::array::from_fn(|i| (i & 0xFF) as u8);
        let mut out_max = None;
        encode_fast_packet(126996, 0x21, 6, 7, &max_payload, |f| {
            out_max = reasm.process_frame(f.id(), f.data(), 20);
        })
        .unwrap();
        assert_eq!(out_max.unwrap().data.as_slice(), &max_payload);
    }

    #[test]
    fn fast_packet_interleaved_out_of_order_and_timeout() {
        let mut reasm = FastPacketReassembler::<4>::new(500);
        let p_a: [u8; 13] = [0xAA; 13];
        let p_b: [u8; 13] = [0xBB; 13];
        let mut fa: heapless::Vec<Frame, 4> = heapless::Vec::new();
        let mut fb: heapless::Vec<Frame, 4> = heapless::Vec::new();
        encode_fast_packet(127489, 0x01, 2, 1, &p_a, |f| {
            let _ = fa.push(f);
        })
        .unwrap();
        encode_fast_packet(129029, 0x02, 3, 2, &p_b, |f| {
            let _ = fb.push(f);
        })
        .unwrap();

        // Interleave frame 0 from A and B
        assert!(reasm.process_frame(fa[0].id(), fa[0].data(), 100).is_none());
        assert!(reasm.process_frame(fb[0].id(), fb[0].data(), 110).is_none());
        assert_eq!(reasm.active_sessions(), 2);

        // Complete A, then B
        assert_eq!(
            reasm.process_frame(fa[1].id(), fa[1].data(), 120).unwrap().data.as_slice(),
            &p_a
        );
        assert_eq!(
            reasm.process_frame(fb[1].id(), fb[1].data(), 130).unwrap().data.as_slice(),
            &p_b
        );
        assert_eq!(reasm.active_sessions(), 0);

        // Out-of-order rejection: send frame 0 then frame 2 (skipping 1)
        let mut f_long: heapless::Vec<Frame, 4> = heapless::Vec::new();
        encode_fast_packet(127489, 0x03, 2, 0, &[0x55; 20], |f| {
            let _ = f_long.push(f);
        })
        .unwrap();
        assert!(reasm.process_frame(f_long[0].id(), f_long[0].data(), 200).is_none());
        assert!(reasm.process_frame(f_long[2].id(), f_long[2].data(), 210).is_none());
        assert_eq!(reasm.active_sessions(), 0);

        // Timeout eviction
        assert!(reasm.process_frame(f_long[0].id(), f_long[0].data(), 300).is_none());
        assert_eq!(reasm.active_sessions(), 1);
        reasm.cleanup_expired(801);
        assert_eq!(reasm.active_sessions(), 0);
    }

    #[test]
    fn j1939_tp_bam_and_rts_reassembly() {
        let mut tp = J1939TpReassembler::<4, 64>::new(1000);
        let target_pgn = 65259u32; // Component Identification (0xFEEB)
        let pgn_bytes = pgn::encode(target_pgn);

        // BAM CM from SA=0x33, 10 bytes, 2 packets
        let cm_id = new_id(pgn::TP_CM, 0x33, 0xFF, 7).unwrap();
        let cm = [0x20, 10, 0, 2, 0xFF, pgn_bytes[0], pgn_bytes[1], pgn_bytes[2]];
        assert!(tp.process_frame(cm_id, &cm, 10).is_none());

        let dt_id = new_id(pgn::TP_DT, 0x33, 0xFF, 7).unwrap();
        assert!(tp
            .process_frame(dt_id, &[1, 10, 11, 12, 13, 14, 15, 16], 20)
            .is_none());
        let msg = tp
            .process_frame(dt_id, &[2, 17, 18, 19, 0xFF, 0xFF, 0xFF, 0xFF], 30)
            .unwrap();
        assert_eq!(msg.pgn, target_pgn);
        assert_eq!(msg.source, 0x33);
        assert_eq!(msg.dest, 0xFF);
        assert_eq!(msg.data.as_slice(), &[10, 11, 12, 13, 14, 15, 16, 17, 18, 19]);
    }
}
