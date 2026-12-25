//! A PNG with 8 bits for each of red, green and blue.

use miniz_oxide::deflate::compress_to_vec_zlib;

/// `pixels` has three bytes for each pixel, row by row from the top.
pub fn encode(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let row = width as usize * 3;
    let mut rows = Vec::with_capacity(pixels.len() + height as usize);
    let mut above: &[u8] = &[];
    for line in pixels.chunks_exact(row.max(1)) {
        // Filter 2: only the difference to the row above, which is mostly 0.
        rows.push(2);
        let old = above.iter().copied().chain(std::iter::repeat(0));
        rows.extend(line.iter().zip(old).map(|(new, old)| new.wrapping_sub(old)));
        above = line;
    }

    let mut head = Vec::with_capacity(13);
    head.extend(width.to_be_bytes());
    head.extend(height.to_be_bytes());
    // 8 bits, RGB, and the only method there is for the other three.
    head.extend([8, 2, 0, 0, 0]);

    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut file, *b"IHDR", &head);
    chunk(&mut file, *b"IDAT", &compress_to_vec_zlib(&rows, 6));
    chunk(&mut file, *b"IEND", &[]);
    file
}

fn chunk(file: &mut Vec<u8>, kind: [u8; 4], content: &[u8]) {
    file.extend((content.len() as u32).to_be_bytes());
    let start = file.len();
    file.extend(kind);
    file.extend(content);
    let sum = crc32fast::hash(file.get(start..).unwrap_or_default());
    file.extend(sum.to_be_bytes());
}
