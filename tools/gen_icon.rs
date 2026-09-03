// 生成 assets/icon.ico：32x32 显示器造型（深色底 + 青色屏幕 + 支架）。
// 用法：rustc --edition 2021 tools/gen_icon.rs -o /tmp/gen_icon && /tmp/gen_icon
// 不引入 ico 编解码依赖，手写 BMP 内嵌 ICO（32bpp，无压缩，tray-icon 可读）。
use std::fs::File;
use std::io::Write;

const W: usize = 32;
const H: usize = 32;

fn main() -> std::io::Result<()> {
    // BGRA 像素：底透明。
    let mut px = vec![0u8; W * H * 4];
    let set = |px: &mut [u8], x: usize, y: usize, b: u8, g: u8, r: u8, a: u8| {
        if x < W && y < H {
            let i = (y * W + x) * 4;
            px[i] = b;
            px[i + 1] = g;
            px[i + 2] = r;
            px[i + 3] = a;
        }
    };
    // 屏幕边框：x 5..27, y 6..22，深灰。
    for x in 5..27 {
        for y in 6..22 {
            set(&mut px, x, y, 0x33, 0x33, 0x33, 0xFF);
        }
    }
    // 屏幕内容：x 7..25, y 8..20，青色渐变。
    for x in 7..25 {
        for y in 8..20 {
            let t = ((x + y) as u8).wrapping_mul(7);
            set(&mut px, x, y, 0xCC, (0x60 + t / 3).min(0xFF), 0x20, 0xFF);
        }
    }
    // 支架：x 14..18, y 22..26；底座：x 10..22, y 26..28。
    for x in 14..18 {
        for y in 22..26 {
            set(&mut px, x, y, 0x55, 0x55, 0x55, 0xFF);
        }
    }
    for x in 10..22 {
        for y in 26..28 {
            set(&mut px, x, y, 0x55, 0x55, 0x55, 0xFF);
        }
    }

    // ICO 文件头（单张 1bpp 蒙版 + 32bpp XOR 位图，BMP 头）。
    let row_stride = W * 4;
    let xor_size = (row_stride * H) as u32;
    let mask_row = ((W + 31) / 32) * 4;
    let mask_size = (mask_row * H) as u32;
    // 蒙版：全 0（全不透明处由 alpha 决定；透明像素 alpha=0 但 AND=0 会显示黑底——
    // Windows 会结合 alpha，这里置全 0 并依赖 32bpp alpha）。
    let mask = vec![0u8; mask_size as usize];
    let bmp_size = 40 + xor_size + mask_size;

    let mut f = File::create("assets/icon.ico")?;
    // ICONDIR
    f.write_all(&[0, 0, 1, 0, 1, 0])?;
    // ICONDIRENTRY: 32x32, 0 色，1 平面，32bpp，总大小，偏移 6+16=22。
    let entry_size = (bmp_size).to_le_bytes();
    let offset = (6u32 + 16).to_le_bytes();
    f.write_all(&[32, 32, 0, 0, 1, 0, 32, 0])?;
    f.write_all(&entry_size)?;
    f.write_all(&offset)?;
    // BITMAPINFOHEADER: 高 = 2*H（含蒙版）。
    f.write_all(&40u32.to_le_bytes())?;
    f.write_all(&(W as i32).to_le_bytes())?;
    f.write_all(&((H * 2) as i32).to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&32u16.to_le_bytes())?;
    f.write_all(&0u32.to_le_bytes())?; // BI_RGB
    f.write_all(&xor_size.to_le_bytes())?;
    f.write_all(&0i32.to_le_bytes())?;
    f.write_all(&0i32.to_le_bytes())?;
    f.write_all(&0u32.to_le_bytes())?;
    f.write_all(&0u32.to_le_bytes())?;
    // XOR 位图：BMP 自底向上，逐行翻转。
    for y in (0..H).rev() {
        f.write_all(&px[y * row_stride..(y + 1) * row_stride])?;
    }
    f.write_all(&mask)?;
    println!("assets/icon.ico written ({} bytes)", 6 + 16 + bmp_size);
    Ok(())
}
