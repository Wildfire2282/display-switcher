// 生成 assets/icon.ico：高分屏适配多尺寸（16x16, 24x24, 32x32, 48x48）显示器造型 ICO。
// 用法：rustc --edition 2021 tools/gen_icon.rs -o /tmp/gen_icon && /tmp/gen_icon
use std::fs::File;
use std::io::Write;

fn render_icon(size: usize) -> (u8, u8, Vec<u8>) {
    let w = size;
    let h = size;
    let mut px = vec![0u8; w * h * 4];
    let set = |px: &mut [u8], x: usize, y: usize, b: u8, g: u8, r: u8, a: u8| {
        if x < w && y < h {
            let i = (y * w + x) * 4;
            px[i] = b;
            px[i + 1] = g;
            px[i + 2] = r;
            px[i + 3] = a;
        }
    };

    let f = size as f32 / 32.0;
    let x1 = (4.0 * f).round() as usize;
    let x2 = (28.0 * f).round() as usize;
    let y1 = (4.0 * f).round() as usize;
    let y2 = (21.0 * f).round() as usize;
    for x in x1..x2 {
        for y in y1..y2 {
            set(&mut px, x, y, 0x22, 0x22, 0x22, 0xFF);
        }
    }

    let sx1 = (6.0 * f).round() as usize;
    let sx2 = (26.0 * f).round() as usize;
    let sy1 = (6.0 * f).round() as usize;
    let sy2 = (19.0 * f).round() as usize;
    for x in sx1..sx2 {
        for y in sy1..sy2 {
            let t = ((x + y) * 7) as u8;
            set(&mut px, x, y, 0xCC, (0x60 + t / 3).min(0xFF), 0x20, 0xFF);
        }
    }

    let nx1 = (14.0 * f).round() as usize;
    let nx2 = (18.0 * f).round() as usize;
    let ny1 = (21.0 * f).round() as usize;
    let ny2 = (26.0 * f).round() as usize;
    for x in nx1..nx2 {
        for y in ny1..ny2 {
            set(&mut px, x, y, 0x55, 0x55, 0x55, 0xFF);
        }
    }

    let bx1 = (10.0 * f).round() as usize;
    let bx2 = (22.0 * f).round() as usize;
    let by1 = (26.0 * f).round() as usize;
    let by2 = (28.0 * f).round() as usize;
    for x in bx1..bx2 {
        for y in by1..by2 {
            set(&mut px, x, y, 0x66, 0x66, 0x66, 0xFF);
        }
    }

    let row_stride = w * 4;
    let xor_size = (row_stride * h) as u32;
    let mask_row = ((w + 31) / 32) * 4;
    let mask_size = (mask_row * h) as u32;
    let mask = vec![0u8; mask_size as usize];

    let mut img_data = Vec::new();
    img_data.extend_from_slice(&40u32.to_le_bytes()); // biSize
    img_data.extend_from_slice(&(w as i32).to_le_bytes()); // biWidth
    img_data.extend_from_slice(&((h * 2) as i32).to_le_bytes()); // biHeight
    img_data.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    img_data.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    img_data.extend_from_slice(&0u32.to_le_bytes()); // biCompression (BI_RGB)
    img_data.extend_from_slice(&xor_size.to_le_bytes()); // biSizeImage
    img_data.extend_from_slice(&0i32.to_le_bytes());
    img_data.extend_from_slice(&0i32.to_le_bytes());
    img_data.extend_from_slice(&0u32.to_le_bytes());
    img_data.extend_from_slice(&0u32.to_le_bytes());

    for y in (0..h).rev() {
        img_data.extend_from_slice(&px[y * row_stride..(y + 1) * row_stride]);
    }
    img_data.extend_from_slice(&mask);

    (w as u8, h as u8, img_data)
}

fn main() -> std::io::Result<()> {
    let sizes = [16, 24, 32, 48];
    let images: Vec<_> = sizes.into_iter().map(render_icon).collect();

    let mut f = File::create("assets/icon.ico")?;
    // ICONDIR: idReserved=0, idType=1, idCount=images.len()
    f.write_all(&0u16.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&(images.len() as u16).to_le_bytes())?;

    let mut offset = 6 + 16 * images.len() as u32;
    for (w, h, data) in &images {
        f.write_all(&[*w, *h, 0, 0])?; // bWidth, bHeight, bColorCount, bReserved
        f.write_all(&1u16.to_le_bytes())?; // wPlanes
        f.write_all(&32u16.to_le_bytes())?; // wBitCount
        f.write_all(&(data.len() as u32).to_le_bytes())?; // dwBytesInRes
        f.write_all(&offset.to_le_bytes())?; // dwImageOffset
        offset += data.len() as u32;
    }

    for (_, _, data) in &images {
        f.write_all(data)?;
    }

    println!("assets/icon.ico generated with sizes: {:?}", sizes);
    Ok(())
}
