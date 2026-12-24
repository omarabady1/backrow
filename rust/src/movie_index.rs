//! When the lines of a movie's own subtitles are said, read from the file's index. An index holds
//! the time of every line, and is a small part of the file: the movie doesn't have to be here.

use crate::align::{Kind, Reference};
use crate::mpv::ByteStream;
use std::collections::HashMap;

/// Indexes are a few megabytes at most.
const MOST_BYTES: u64 = 64 * 1024 * 1024;
/// Parts looked through at the start of a file before giving up on it.
const MOST_PARTS: usize = 64;

/// Each of the movie's own subtitle tracks, the one with the most lines first. None when the file
/// couldn't be read, for now.
pub fn own_lines(movie: &mut dyn ByteStream, length: f64) -> Option<Vec<Reference>> {
    let size = movie.size();
    let head = read(movie, 0, size.min(12))?;
    let mut tracks = if head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        matroska(movie)?
    } else if head.get(4..8) == Some(b"ftyp") {
        mp4(movie)?
    } else {
        Vec::new()
    };
    for track in &mut tracks {
        track.covers = vec![(0.0, length)];
        track.spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    tracks.sort_by_key(|track| std::cmp::Reverse(track.spans.len()));
    Some(tracks)
}

fn read(movie: &mut dyn ByteStream, at: u64, length: u64) -> Option<Vec<u8>> {
    if length > MOST_BYTES || at + length > movie.size() || !movie.seek(at) {
        return None;
    }
    let mut bytes = vec![0; length as usize];
    let mut here = 0;
    while here < bytes.len() {
        match movie.read(&mut bytes[here..])? {
            0 => return None,
            read => here += read,
        }
    }
    Some(bytes)
}

fn number(bytes: &[u8]) -> u64 {
    let last = &bytes[bytes.len().saturating_sub(8)..];
    last.iter().fold(0, |all, byte| all << 8 | u64::from(*byte))
}

// ---- Matroska and WebM ----

const SEGMENT: u64 = 0x1853_8067;
const SEEK_HEAD: u64 = 0x114d_9b74;
const INFO: u64 = 0x1549_a966;
const TRACKS: u64 = 0x1654_ae6b;
const CUES: u64 = 0x1c53_bb6b;
const CLUSTER: u64 = 0x1f43_b675;

/// An element's id, how long its head is, and how long what's in it is, if it says.
fn element(bytes: &[u8]) -> Option<(u64, usize, Option<u64>)> {
    let id_length = bytes.first()?.leading_zeros() as usize + 1;
    let id = number(bytes.get(..id_length).filter(|id| id.len() <= 4)?);
    let first = *bytes.get(id_length)?;
    let size_length = first.leading_zeros() as usize + 1;
    let size = bytes.get(id_length..id_length + size_length)?;
    let ones = (1u64 << (7 * size_length.min(8))) - 1;
    let size = number(size) & ones;
    Some((id, id_length + size_length, (size != ones).then_some(size)))
}

/// What's in an element: each one's id and bytes.
fn children(mut bytes: &[u8]) -> impl Iterator<Item = (u64, &[u8])> {
    std::iter::from_fn(move || {
        let (id, head, size) = element(bytes)?;
        let end = head.checked_add(size? as usize)?;
        let inside = bytes.get(head..end)?;
        bytes = &bytes[end..];
        Some((id, inside))
    })
}

fn child(bytes: &[u8], wanted: u64) -> Option<&[u8]> {
    children(bytes)
        .find(|(id, _)| *id == wanted)
        .map(|(_, bytes)| bytes)
}

fn matroska(movie: &mut dyn ByteStream) -> Option<Vec<Reference>> {
    let head_at = |movie: &mut dyn ByteStream, at: u64| {
        let length = 12.min(movie.size().saturating_sub(at));
        element(&read(movie, at, length)?)
    };
    let (_, head, size) = head_at(movie, 0)?;
    let segment = head as u64 + size?;
    let (id, head, _) = head_at(movie, segment)?;
    if id != SEGMENT {
        return Some(Vec::new());
    }
    let start = segment + head as u64;
    let mut parts: HashMap<u64, Vec<u8>> = HashMap::new();
    let mut elsewhere: Vec<(u64, u64)> = Vec::new();
    let mut at = start;
    for _ in 0..MOST_PARTS {
        if at + 12 > movie.size() {
            break;
        }
        let (id, head, size) = head_at(movie, at)?;
        let Some(size) = size.filter(|_| id != CLUSTER) else {
            break;
        };
        if [SEEK_HEAD, INFO, TRACKS, CUES].contains(&id) {
            let bytes = read(movie, at + head as u64, size)?;
            if id == SEEK_HEAD {
                let seeks = children(&bytes).filter(|(id, _)| *id == 0x4dbb);
                elsewhere.extend(seeks.filter_map(|(_, seek)| {
                    Some((number(child(seek, 0x53ab)?), number(child(seek, 0x53ac)?)))
                }));
            }
            parts.insert(id, bytes);
        }
        at += head as u64 + size;
    }
    for (id, place) in elsewhere {
        if [INFO, TRACKS, CUES].contains(&id) && !parts.contains_key(&id) {
            let at = start.checked_add(place)?;
            if at + 12 > movie.size() {
                continue;
            }
            if let (found, head, Some(size)) = head_at(movie, at)?
                && found == id
            {
                parts.insert(id, read(movie, at + head as u64, size)?);
            }
        }
    }
    let (Some(tracks), Some(cues)) = (parts.get(&TRACKS), parts.get(&CUES)) else {
        return Some(Vec::new());
    };
    let scale = parts.get(&INFO).and_then(|info| child(info, 0x2a_d7b1));
    let scale = scale.map_or(1_000_000, number) as f64 / 1e9;
    let is_subtitles = |track: &&[u8]| child(track, 0x83).is_some_and(|kind| number(kind) == 0x11);
    let tracks = children(tracks).filter(|(id, _)| *id == 0xae);
    let tracks = tracks.map(|(_, track)| track).filter(is_subtitles);
    // Every line's start, and its length if it's given.
    let mut said: HashMap<u64, Vec<(f64, Option<f64>)>> = tracks
        .filter_map(|track| Some((number(child(track, 0xd7)?), Vec::new())))
        .collect();
    for (_, point) in children(cues).filter(|(id, _)| *id == 0xbb) {
        let Some(at) = child(point, 0xb3) else {
            continue;
        };
        let at = number(at) as f64 * scale;
        for (_, place) in children(point).filter(|(id, _)| *id == 0xb7) {
            let track = child(place, 0xf7).map(number);
            if let Some(lines) = track.and_then(|track| said.get_mut(&track)) {
                lines.push((
                    at,
                    child(place, 0xb2).map(|length| number(length) as f64 * scale),
                ));
            }
        }
    }
    let track = |lines: Vec<(f64, Option<f64>)>| {
        // Subtitles made of pictures don't say how long: another moment takes them away.
        let known = lines.iter().filter(|(_, length)| length.is_some()).count();
        Reference {
            kind: if known * 2 > lines.len() {
                Kind::Lines
            } else {
                Kind::Moments
            },
            spans: lines
                .into_iter()
                .map(|(at, length)| (at, at + length.unwrap_or_default()))
                .collect(),
            covers: Vec::new(),
        }
    };
    Some(said.into_values().map(track).collect())
}

// ---- MP4 ----

/// A box's name, how long its head is, and how long it is with everything in it.
fn mp4_box(bytes: &[u8]) -> Option<(&[u8], usize, u64)> {
    let size = number(bytes.get(..4)?);
    let name = bytes.get(4..8)?;
    let (head, size) = match size {
        1 => (16, number(bytes.get(8..16)?)),
        size => (8, size),
    };
    (size >= head as u64).then_some((name, head, size))
}

fn boxes(mut bytes: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let (name, head, size) = mp4_box(bytes)?;
        let inside = bytes.get(head..size as usize)?;
        bytes = &bytes[size as usize..];
        Some((name, inside))
    })
}

fn inside<'a>(bytes: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(bytes, |bytes, wanted| {
        let mut all = boxes(bytes);
        all.find(|(name, _)| name == wanted)
            .map(|(_, inside)| inside)
    })
}

/// The number of 4 bytes at this place.
fn at(bytes: &[u8], place: usize) -> Option<u64> {
    bytes.get(place..place + 4).map(number)
}

fn mp4(movie: &mut dyn ByteStream) -> Option<Vec<Reference>> {
    let mut place = 0;
    for _ in 0..MOST_PARTS {
        let left = movie.size().saturating_sub(place);
        if left < 8 {
            break;
        }
        let bytes = read(movie, place, left.min(16))?;
        let Some((name, head, size)) = mp4_box(&bytes) else {
            break;
        };
        if name == b"moov" {
            let moov = read(movie, place + head as u64, size - head as u64)?;
            let ticks = inside(&moov, &[b"mvhd"]).and_then(per_second);
            let tracks = boxes(&moov).filter(|(name, _)| *name == b"trak");
            return Some(
                tracks
                    .filter_map(|(_, track)| mp4_track(track, ticks?))
                    .collect(),
            );
        }
        place += size;
    }
    Some(Vec::new())
}

/// What an `mvhd` or `mdhd` counts time in.
fn per_second(header: &[u8]) -> Option<f64> {
    let place = if header.first() == Some(&1) { 20 } else { 12 };
    at(header, place)
        .filter(|ticks| *ticks > 0)
        .map(|ticks| ticks as f64)
}

fn mp4_track(track: &[u8], movie_ticks: f64) -> Option<Reference> {
    let media = inside(track, &[b"mdia"])?;
    let kind = inside(media, &[b"hdlr"])?.get(8..12)?;
    if ![b"sbtl", b"subt", b"text"].iter().any(|name| kind == *name) {
        return None;
    }
    let ticks = inside(media, &[b"mdhd"]).and_then(per_second)?;
    let table = inside(media, &[b"minf", b"stbl"])?;
    let (times, sizes) = (inside(table, &[b"stts"])?, inside(table, &[b"stsz"])?);
    // Where the track begins in the movie: an empty edit holds it back, another skips its start.
    let mut begins = 0.0;
    if let Some(edits) = inside(track, &[b"edts", b"elst"]) {
        let long = edits.first() == Some(&1);
        let (each, wide) = if long { (20, 8) } else { (12, 4) };
        for edit in edits.get(8..)?.chunks_exact(each) {
            let skips = number(&edit[wide..2 * wide]);
            if skips != if long { u64::MAX } else { u32::MAX.into() } {
                begins -= skips as f64 / ticks;
                break;
            }
            begins += number(&edit[..wide]) as f64 / movie_ticks;
        }
    }
    let same_size = at(sizes, 4)?;
    let mut spans = Vec::new();
    let (mut now, mut sample) = (0u64, 0);
    for run in times.get(8..)?.as_chunks::<8>().0 {
        for _ in 0..number(&run[..4]) {
            let length = number(&run[4..]);
            // The time between lines is filled with empty ones.
            let bytes = match same_size {
                0 => at(sizes, 12 + 4 * sample)?,
                size => size,
            };
            if bytes > 2 {
                let from = now as f64 / ticks + begins;
                spans.push((from, from + length as f64 / ticks));
            }
            now += length;
            sample += 1;
        }
    }
    Some(Reference {
        kind: Kind::Lines,
        spans,
        covers: Vec::new(),
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub struct Memory(pub Vec<u8>, pub usize);

    impl ByteStream for Memory {
        fn read(&mut self, buffer: &mut [u8]) -> Option<usize> {
            let left = &self.0[self.1.min(self.0.len())..];
            let read = left.len().min(buffer.len());
            buffer[..read].copy_from_slice(&left[..read]);
            self.1 += read;
            Some(read)
        }
        fn seek(&mut self, to: u64) -> bool {
            self.1 = to as usize;
            true
        }
        fn size(&self) -> u64 {
            self.0.len() as u64
        }
    }

    fn own(bytes: Vec<u8>) -> Option<Vec<Reference>> {
        own_lines(&mut Memory(bytes, 0), 100.0)
    }

    /// An element with a size of 4 bytes.
    fn ebml(id: u32, inside: &[u8]) -> Vec<u8> {
        let id = id.to_be_bytes();
        let id = &id[id.iter().take_while(|byte| **byte == 0).count()..];
        let size = (inside.len() as u32 | 0x1000_0000).to_be_bytes();
        [id, &size, inside].concat()
    }

    fn matroska_file(cues_where_said: bool) -> Vec<u8> {
        let track = |number: u8, kind: u8| {
            ebml(0xae, &[ebml(0xd7, &[number]), ebml(0x83, &[kind])].concat())
        };
        let tracks = ebml(
            0x1654_ae6b,
            &[track(1, 1), track(3, 0x11), track(4, 0x11)].concat(),
        );
        let info = ebml(0x1549_a966, &ebml(0x2a_d7b1, &1_000_000u32.to_be_bytes()));
        let cluster = ebml(0x1f43_b675, &[0; 300]);
        let place = |track: u8, length: Option<u16>| {
            let length = length.map(|length| ebml(0xb2, &length.to_be_bytes()));
            ebml(
                0xb7,
                &[ebml(0xf7, &[track]), length.unwrap_or_default()].concat(),
            )
        };
        let point = |at: u16, places: &[Vec<u8>]| {
            ebml(
                0xbb,
                &[ebml(0xb3, &at.to_be_bytes()), places.concat()].concat(),
            )
        };
        let cues = [
            point(0, &[place(1, None)]),
            point(1500, &[place(3, Some(2000)), place(4, None)]),
            point(3500, &[place(4, None)]),
            point(9000, &[place(1, None), place(3, Some(1000))]),
            point(9500, &[place(4, None)]),
        ];
        let cues = ebml(0x1c53_bb6b, &cues.concat());
        let seek = |at: u32| {
            let at = if cues_where_said { at } else { at + 1 };
            let seek = [
                ebml(0x53ab, &0x1c53_bb6bu32.to_be_bytes()),
                ebml(0x53ac, &at.to_be_bytes()),
            ];
            ebml(0x114d_9b74, &ebml(0x4dbb, &seek.concat()))
        };
        let before = seek(0).len() + info.len() + tracks.len() + cluster.len();
        let segment = [seek(before as u32), info, tracks, cluster, cues].concat();
        [ebml(0x1a45_dfa3, &[0; 5]), ebml(0x1853_8067, &segment)].concat()
    }

    #[test]
    fn reads_when_lines_are_said_from_a_matroska_index() {
        let found = own(matroska_file(true)).unwrap();
        // The picture's places aren't lines.
        assert_eq!(found.len(), 2);
        let (moments, lines) = (&found[0], &found[1]);
        assert_eq!(
            (lines.kind, &lines.covers),
            (Kind::Lines, &vec![(0.0, 100.0)])
        );
        assert_eq!(lines.spans, [(1.5, 3.5), (9.0, 10.0)]);
        assert_eq!(moments.kind, Kind::Moments);
        assert_eq!(moments.spans, [(1.5, 1.5), (3.5, 3.5), (9.5, 9.5)]);
    }

    fn mp4_part(name: &[u8; 4], inside: &[u8]) -> Vec<u8> {
        [&(inside.len() as u32 + 8).to_be_bytes(), &name[..], inside].concat()
    }

    fn words(numbers: &[u32]) -> Vec<u8> {
        numbers
            .iter()
            .flat_map(|number| number.to_be_bytes())
            .collect()
    }

    #[test]
    fn reads_when_lines_are_said_from_an_mp4_index() {
        let table = [
            // Two samples of 1.5 s, then two of 2 s, of which the first and third are empty.
            mp4_part(b"stts", &words(&[0, 2, 2, 1500, 2, 2000])),
            mp4_part(b"stsz", &words(&[0, 0, 4, 2, 20, 2, 30])),
        ];
        let table = mp4_part(b"minf", &mp4_part(b"stbl", &table.concat()));
        let track = |kind: &[u8; 4]| {
            let kind = [&[0; 8], &kind[..], &[0; 12]].concat();
            let media = [
                mp4_part(b"mdhd", &words(&[0, 0, 0, 1000, 0])),
                mp4_part(b"hdlr", &kind),
            ];
            let media = mp4_part(b"mdia", &[media.concat(), table.clone()].concat());
            // Held back for half a second.
            let edits = words(&[0, 2, 300, u32::MAX, 0x1_0000, 9000, 0, 0x1_0000]);
            mp4_part(
                b"trak",
                &[mp4_part(b"edts", &mp4_part(b"elst", &edits)), media].concat(),
            )
        };
        let header = mp4_part(b"mvhd", &words(&[0, 0, 0, 600, 0]));
        let moov = mp4_part(b"moov", &[header, track(b"vide"), track(b"sbtl")].concat());
        let file = [
            mp4_part(b"ftyp", &[0; 8]),
            mp4_part(b"mdat", &[7; 500]),
            moov,
        ]
        .concat();
        let found = own(file).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].spans, [(2.0, 3.5), (5.5, 7.5)]);
    }

    #[test]
    fn makes_nothing_of_other_files() {
        assert_eq!(own(vec![0; 500]), Some(Vec::new()));
        assert_eq!(own(matroska_file(false)), Some(Vec::new()));
        // Not all of it is there.
        for file in [
            matroska_file(true),
            [mp4_part(b"ftyp", &[0; 8]), words(&[900]), b"moov".to_vec()].concat(),
        ] {
            for length in 0..file.len() {
                own(file[..length].to_vec());
            }
        }
    }
}
