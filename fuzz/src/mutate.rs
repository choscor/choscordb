use choscordb_fuzz_targets::server::{Conversation, Protocol};
use libfuzzer_sys::fuzzer_mutate;

const MAX_PACKET_GROWTH: usize = 64;
const EDGE_BYTES: [u8; 8] = [0x00, 0x01, 0x7f, 0x80, 0xfb, 0xfc, 0xfe, 0xff];
const POSTGRES_NULL: [u8; 4] = [0xff; 4];
const POSTGRES_ROW: u8 = b'D';
const POSTGRES_COLUMNS: u8 = b'T';
const POSTGRES_TYPES: [u32; 18] = [
    0, 16, 17, 18, 19, 20, 21, 23, 25, 26, 700, 701, 1007, 1009, 1184, 1700, 2950, 3802,
];

struct Random(u32);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as usize % limit.max(1)
    }

    fn of<'a, T>(&mut self, items: &'a mut [T]) -> Option<&'a mut T> {
        let index = self.below(items.len());
        items.get_mut(index)
    }

    fn edge(&mut self) -> u8 {
        EDGE_BYTES[self.below(EDGE_BYTES.len())]
    }
}

pub fn conversation(
    protocol: Protocol,
    data: &mut [u8],
    size: usize,
    max_size: usize,
    seed: u32,
) -> Option<usize> {
    let mut conversation: Conversation = serde_json::from_slice(data.get(..size)?).ok()?;
    let mut random = Random(seed | 1);
    for _ in 0..=random.below(3) {
        if random.below(12) == 0 {
            rearrange(&mut conversation.replies, &mut random);
        } else {
            let reply = random.of(&mut conversation.replies)?;
            if random.below(5) == 0 {
                rearrange(&mut reply.packets, &mut random);
            } else if let Some(packet) = random.of(&mut reply.packets) {
                damage(protocol, &mut packet.0, &mut random);
            }
        }
    }
    let bytes = serde_json::to_vec(&conversation).ok()?;
    if bytes.len() > max_size {
        return None;
    }
    data.get_mut(..bytes.len())?.copy_from_slice(&bytes);
    Some(bytes.len())
}

fn rearrange<T: Clone>(items: &mut Vec<T>, random: &mut Random) {
    if items.is_empty() {
        return;
    }
    let (from, to) = (random.below(items.len()), random.below(items.len()));
    match random.below(3) {
        0 => items.swap(from, to),
        1 => items.insert(to, items[from].clone()),
        _ => drop(items.remove(from)),
    }
}

fn damage(protocol: Protocol, packet: &mut Vec<u8>, random: &mut Random) {
    if protocol == Protocol::Postgres && random.below(3) > 0 {
        match packet.first() {
            Some(&POSTGRES_ROW) => return change_postgres_field(packet, random),
            Some(&POSTGRES_COLUMNS) => return change_postgres_type(packet, random),
            _ => {}
        }
    }
    let at = random.below(packet.len());
    match random.below(5) {
        0 => packet.insert(at, random.edge()),
        1 if !packet.is_empty() => drop(packet.remove(at)),
        2 => packet.truncate(at),
        3 => {
            let (width, byte) = (1 << random.below(4), random.edge());
            packet
                .iter_mut()
                .skip(at)
                .take(width)
                .for_each(|slot| *slot = byte);
        }
        _ => {
            let size = packet.len();
            packet.resize(size + MAX_PACKET_GROWTH, 0);
            let changed = fuzzer_mutate(packet, size, size + MAX_PACKET_GROWTH);
            packet.truncate(changed);
        }
    }
}

fn change_postgres_field(packet: &mut Vec<u8>, random: &mut Random) {
    let mut fields = Vec::new();
    let mut at = 3;
    while let Some(length) = packet.get(at..at + 4) {
        let length = i32::from_be_bytes(length.try_into().unwrap()).max(0) as usize;
        let end = at + 4 + length;
        if end > packet.len() {
            break;
        }
        fields.push(at..end);
        at = end;
    }
    let Some(field) = random.of(&mut fields).cloned() else {
        return;
    };
    let replacement = match random.below(3) {
        0 => POSTGRES_NULL.to_vec(),
        1 => {
            let value = vec![random.edge(); random.below(10)];
            [&(value.len() as u32).to_be_bytes(), value.as_slice()].concat()
        }
        _ => {
            let mut same = packet[field.clone()].to_vec();
            let at = 4 + random.below(same.len().saturating_sub(4));
            if let Some(byte) = same.get_mut(at) {
                *byte = random.edge();
            }
            same
        }
    };
    packet.splice(field, replacement);
}

fn change_postgres_type(packet: &mut Vec<u8>, random: &mut Random) {
    let mut types = Vec::new();
    let mut at = 3;
    while let Some(name) = packet
        .get(at..)
        .and_then(|rest| rest.iter().position(|b| *b == 0))
    {
        types.push(at + name + 7);
        at += name + 19;
    }
    let kind = POSTGRES_TYPES[random.below(POSTGRES_TYPES.len())].to_be_bytes();
    if let Some(slot) = random
        .of(&mut types)
        .and_then(|at| packet.get_mut(*at..*at + 4))
    {
        slot.copy_from_slice(&kind);
    }
}
