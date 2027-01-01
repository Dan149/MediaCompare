use criterion::{Criterion, black_box, criterion_group, criterion_main};
use image::RgbImage;
use mc_media::{compare_images_pixel, compute_image_signature};

fn make_img(w: u32, h: u32, delta: u8) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([
            ((x * 3 + y * 5) % 255) as u8,
            ((x * 7 + y * 2) % 255) as u8,
            ((x + y + u32::from(delta)) % 255) as u8,
        ])
    })
}

fn bench_media(c: &mut Criterion) {
    let a = make_img(512, 512, 0);
    let b = make_img(512, 512, 8);

    c.bench_function("image_signature_512", |bencher| {
        bencher.iter(|| black_box(compute_image_signature(&a).unwrap()));
    });

    c.bench_function("image_ssim_512", |bencher| {
        bencher.iter(|| black_box(compare_images_pixel(&a, &b).unwrap()));
    });
}

criterion_group!(benches, bench_media);
criterion_main!(benches);
