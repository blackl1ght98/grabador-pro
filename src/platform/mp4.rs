//! Reescritura del MP4 para dejar el índice (`moov`) al principio.
//!
//! Media Foundation escribe el índice al final; para compartir o reproducir
//! por red conviene que esté antes de los datos (`mdat`). Se mueve el bloque
//! y se corrigen los desplazamientos de los chunks (`stco`/`co64`).

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

use anyhow::{Result, anyhow};

#[derive(Clone, Copy)]
struct Mp4Box {
    offset: u64,
    size: u64,
    kind: [u8; 4],
    header: u64,
}

fn read_box(file: &mut File, length: u64) -> Result<Option<Mp4Box>> {
    let offset = file.stream_position()?;
    if offset + 8 > length {
        return Ok(None);
    }
    let mut header = [0u8; 8];
    file.read_exact(&mut header)?;
    let mut size = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as u64;
    let kind = [header[4], header[5], header[6], header[7]];
    let mut box_header = 8u64;
    if size == 1 {
        let mut large = [0u8; 8];
        file.read_exact(&mut large)?;
        size = u64::from_be_bytes(large);
        box_header = 16;
    } else if size == 0 {
        size = length - offset;
    }
    if size < box_header {
        return Ok(None);
    }
    Ok(Some(Mp4Box {
        offset,
        size,
        kind,
        header: box_header,
    }))
}

/// Corrige los desplazamientos de chunks del bloque `moov`.
fn patch_offsets(data: &mut [u8], delta: u64) {
    let mut position = 0usize;
    while position + 8 <= data.len() {
        let size = u32::from_be_bytes([
            data[position],
            data[position + 1],
            data[position + 2],
            data[position + 3],
        ]) as usize;
        let kind = [
            data[position + 4],
            data[position + 5],
            data[position + 6],
            data[position + 7],
        ];
        if size < 8 || position + size > data.len() {
            break;
        }
        let payload = position + 8;
        let end = position + size;
        match &kind {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => {
                patch_offsets(&mut data[payload..end], delta);
            }
            b"stco" => {
                if payload + 8 <= end {
                    let count = u32::from_be_bytes([
                        data[payload + 4],
                        data[payload + 5],
                        data[payload + 6],
                        data[payload + 7],
                    ]) as usize;
                    for index in 0..count {
                        let at = payload + 8 + index * 4;
                        if at + 4 > end {
                            break;
                        }
                        let value = u32::from_be_bytes([
                            data[at],
                            data[at + 1],
                            data[at + 2],
                            data[at + 3],
                        ]) as u64
                            + delta;
                        data[at..at + 4].copy_from_slice(&(value as u32).to_be_bytes());
                    }
                }
            }
            b"co64" => {
                if payload + 8 <= end {
                    let count = u32::from_be_bytes([
                        data[payload + 4],
                        data[payload + 5],
                        data[payload + 6],
                        data[payload + 7],
                    ]) as usize;
                    for index in 0..count {
                        let at = payload + 8 + index * 8;
                        if at + 8 > end {
                            break;
                        }
                        let mut bytes = [0u8; 8];
                        bytes.copy_from_slice(&data[at..at + 8]);
                        let value = u64::from_be_bytes(bytes) + delta;
                        data[at..at + 8].copy_from_slice(&value.to_be_bytes());
                    }
                }
            }
            _ => {}
        }
        position = end;
    }
}

/// Deja `moov` antes de `mdat`. Devuelve `true` si el archivo cambió.
pub fn fast_start(path: &Path) -> Result<bool> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let mut boxes = Vec::new();
    loop {
        let entry = read_box(&mut file, length)?;
        let Some(entry) = entry else { break };
        file.seek(SeekFrom::Start(entry.offset + entry.size))?;
        boxes.push(entry);
    }
    let Some(moov_index) = boxes.iter().position(|entry| &entry.kind == b"moov") else {
        return Ok(false);
    };
    let Some(mdat_index) = boxes.iter().position(|entry| &entry.kind == b"mdat") else {
        return Ok(false);
    };
    if moov_index < mdat_index {
        // Ya está al principio.
        return Ok(false);
    }

    let moov = boxes[moov_index];
    let mut moov_data = vec![0u8; moov.size as usize];
    file.seek(SeekFrom::Start(moov.offset))?;
    file.read_exact(&mut moov_data)?;
    // Todo lo que va tras el punto de inserción se desplaza `moov.size`.
    let header = moov.header as usize;
    if moov_data.len() <= header {
        return Err(anyhow!("moov vacío"));
    }
    patch_offsets(&mut moov_data[header..], moov.size);

    let temp = path.with_extension("faststart.tmp");
    {
        let mut output = File::create(&temp)?;
        for entry in &boxes {
            if &entry.kind == b"moov" {
                continue;
            }
            if &entry.kind == b"mdat" {
                output.write_all(&moov_data)?;
            }
            if entry.size == 0 {
                continue;
            }
            file.seek(SeekFrom::Start(entry.offset))?;
            let mut remaining = entry.size;
            let mut chunk = vec![0u8; (1 << 20) as usize];
            while remaining > 0 {
                let take = remaining.min(chunk.len() as u64) as usize;
                file.read_exact(&mut chunk[..take])?;
                output.write_all(&chunk[..take])?;
                remaining -= take as u64;
            }
        }
    }
    std::fs::rename(&temp, path)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&((payload.len() + 8) as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn mueve_el_indice_al_principio() {
        let path =
            std::env::temp_dir().join(format!("grabador-faststart-{}.mp4", std::process::id()));
        let ftyp = make_box(b"ftyp", &[0u8; 16]);
        let mdat = make_box(b"mdat", &[7u8; 16]);
        let mdat_payload = ftyp.len() as u32 + 8;
        let mut stco_payload = Vec::new();
        stco_payload.extend_from_slice(&0u32.to_be_bytes());
        stco_payload.extend_from_slice(&1u32.to_be_bytes());
        stco_payload.extend_from_slice(&mdat_payload.to_be_bytes());
        let stco = make_box(b"stco", &stco_payload);
        let stbl = make_box(b"stbl", &stco);
        let minf = make_box(b"minf", &stbl);
        let mdia = make_box(b"mdia", &minf);
        let trak = make_box(b"trak", &mdia);
        let moov = make_box(b"moov", &trak);
        let original: Vec<u8> = [ftyp.clone(), mdat, moov.clone()].concat();
        std::fs::write(&path, &original).unwrap();

        assert!(fast_start(&path).unwrap());
        // La segunda vez ya está al principio.
        assert!(!fast_start(&path).unwrap());

        let result = std::fs::read(&path).unwrap();
        assert_eq!(&result[4..8], b"ftyp");
        let moov_at = ftyp.len();
        assert_eq!(&result[moov_at + 4..moov_at + 8], b"moov");
        let mdat_at = moov_at + moov.len();
        assert_eq!(&result[mdat_at + 4..mdat_at + 8], b"mdat");
        // El chunk apunta al nuevo payload de mdat.
        let stco_at = result.windows(4).position(|w| w == b"stco").unwrap() - 4;
        let entry = u32::from_be_bytes([
            result[stco_at + 16],
            result[stco_at + 17],
            result[stco_at + 18],
            result[stco_at + 19],
        ]);
        assert_eq!(entry as usize, mdat_at + 8);
        let _ = std::fs::remove_file(&path);
    }
}
