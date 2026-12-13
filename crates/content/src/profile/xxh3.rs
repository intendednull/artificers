//! Pure-Rust exact `XXH3_64` (default secret, seed 0), matching `xxhash-rust` 0.8.
//!
//! `crates/content` does not directly depend on `xxhash-rust` (dependencies are PM-owned on
//! `main`), so this module implements the standard XXH3-64 algorithm in safe Rust. Unit tests
//! cross-check it against official XXH3 test vectors as well as `sim::sim_id` (12-byte input)
//! and `Tables::compute_content_hash` (multi-block >10 KiB input), both computed by
//! `xxhash-rust`.

const PRIME32_1: u64 = 0x9E37_79B1;
const PRIME32_2: u64 = 0x85EB_CA77;
const PRIME32_3: u64 = 0xC2B2_AE3D;

const PRIME64_1: u64 = 0x9E37_79B1_85EB_CA87;
const PRIME64_2: u64 = 0xC2B2_AE3D_27D4_EB4F;
const PRIME64_3: u64 = 0x1656_67B1_9E37_79F9;
const PRIME64_4: u64 = 0x85EB_CA77_C2B2_AE63;
const PRIME64_5: u64 = 0x27D4_EB2F_1656_67C5;

const PRIME_MX1: u64 = 0x1656_6791_9E37_79F9;
const PRIME_MX2: u64 = 0x9FB2_1C65_1E98_DF25;

/// Standard XXH3 default secret (192 bytes, xxHash v0.8.x).
const KSECRET: [u8; 192] = [
    0xb8, 0xfe, 0x6c, 0x39, 0x23, 0xa4, 0x4b, 0xbe, 0x7c, 0x01, 0x81, 0x2c, 0xf7, 0x21, 0xad, 0x1c,
    0xde, 0xd4, 0x6d, 0xe9, 0x83, 0x90, 0x97, 0xdb, 0x72, 0x40, 0xa4, 0xa4, 0xb7, 0xb3, 0x67, 0x1f,
    0xcb, 0x79, 0xe6, 0x4e, 0xcc, 0xc0, 0xe5, 0x78, 0x82, 0x5a, 0xd0, 0x7d, 0xcc, 0xff, 0x72, 0x21,
    0xb8, 0x08, 0x46, 0x74, 0xf7, 0x43, 0x24, 0x8e, 0xe0, 0x35, 0x90, 0xe6, 0x81, 0x3a, 0x26, 0x4c,
    0x3c, 0x28, 0x52, 0xbb, 0x91, 0xc3, 0x00, 0xcb, 0x88, 0xd0, 0x65, 0x8b, 0x1b, 0x53, 0x2e, 0xa3,
    0x71, 0x64, 0x48, 0x97, 0xa2, 0x0d, 0xf9, 0x4e, 0x38, 0x19, 0xef, 0x46, 0xa9, 0xde, 0xac, 0xd8,
    0xa8, 0xfa, 0x76, 0x3f, 0xe3, 0x9c, 0x34, 0x3f, 0xf9, 0xdc, 0xbb, 0xc7, 0xc7, 0x0b, 0x4f, 0x1d,
    0x8a, 0x51, 0xe0, 0x4b, 0xcd, 0xb4, 0x59, 0x31, 0xc8, 0x9f, 0x7e, 0xc9, 0xd9, 0x78, 0x73, 0x64,
    0xea, 0xc5, 0xac, 0x83, 0x34, 0xd3, 0xeb, 0xc3, 0xc5, 0x81, 0xa0, 0xff, 0xfa, 0x13, 0x63, 0xeb,
    0x17, 0x0d, 0xdd, 0x51, 0xb7, 0xf0, 0xda, 0x49, 0xd3, 0x16, 0x55, 0x26, 0x29, 0xd4, 0x68, 0x9e,
    0x2b, 0x16, 0xbe, 0x58, 0x7d, 0x47, 0xa1, 0xfc, 0x8f, 0xf8, 0xb8, 0xd1, 0x7a, 0xd0, 0x31, 0xce,
    0x45, 0xcb, 0x3a, 0x8f, 0x95, 0x16, 0x04, 0x28, 0xaf, 0xd7, 0xfb, 0xca, 0xbb, 0x4b, 0x40, 0x7e,
];

#[inline]
fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn read_u64_le(buf: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
        buf[off + 4],
        buf[off + 5],
        buf[off + 6],
        buf[off + 7],
    ])
}

#[inline]
fn mult32_to64(x: u32, y: u32) -> u64 {
    u64::from(x).wrapping_mul(u64::from(y))
}

#[inline]
fn mul128_fold64(lhs: u64, rhs: u64) -> u64 {
    let prod = u128::from(lhs).wrapping_mul(u128::from(rhs));
    (prod as u64) ^ ((prod >> 64) as u64)
}

#[inline]
fn xxh64_avalanche(mut h64: u64) -> u64 {
    h64 ^= h64 >> 33;
    h64 = h64.wrapping_mul(PRIME64_2);
    h64 ^= h64 >> 29;
    h64 = h64.wrapping_mul(PRIME64_3);
    h64 ^ (h64 >> 32)
}

#[inline]
fn avalanche(mut h64: u64) -> u64 {
    h64 ^= h64 >> 37;
    h64 = h64.wrapping_mul(PRIME_MX1);
    h64 ^ (h64 >> 32)
}

#[inline]
fn rrmxmx(mut h64: u64, len: u64) -> u64 {
    h64 ^= h64.rotate_left(49) ^ h64.rotate_left(24);
    h64 = h64.wrapping_mul(PRIME_MX2);
    h64 ^= (h64 >> 35).wrapping_add(len);
    h64 = h64.wrapping_mul(PRIME_MX2);
    h64 ^ (h64 >> 28)
}

#[inline]
fn mix16b(input: &[u8], secret: &[u8]) -> u64 {
    let lo = read_u64_le(input, 0) ^ read_u64_le(secret, 0);
    let hi = read_u64_le(input, 8) ^ read_u64_le(secret, 8);
    mul128_fold64(lo, hi)
}

fn accumulate_512(acc: &mut [u64; 8], stripe: &[u8], secret: &[u8]) {
    for i in 0..8 {
        let data_val = read_u64_le(stripe, i * 8);
        let data_key = data_val ^ read_u64_le(secret, i * 8);
        acc[i ^ 1] = acc[i ^ 1].wrapping_add(data_val);
        acc[i] = acc[i].wrapping_add(mult32_to64(data_key as u32, (data_key >> 32) as u32));
    }
}

fn scramble_acc(acc: &mut [u64; 8], secret: &[u8]) {
    for (i, acc_slot) in acc.iter_mut().enumerate() {
        let key64 = read_u64_le(secret, i * 8);
        let mut acc64 = *acc_slot;
        acc64 ^= acc64 >> 47;
        acc64 ^= key64;
        acc64 = acc64.wrapping_mul(PRIME32_1);
        *acc_slot = acc64;
    }
}

fn merge_accs(acc: &[u64; 8], secret: &[u8], start: u64) -> u64 {
    let mut result = start;
    for i in 0..4 {
        let a = acc[i * 2] ^ read_u64_le(secret, i * 16);
        let b = acc[i * 2 + 1] ^ read_u64_le(secret, i * 16 + 8);
        result = result.wrapping_add(mul128_fold64(a, b));
    }
    avalanche(result)
}

/// Computes `XXH3_64bits(input)` with the default secret and seed 0.
pub fn xxh3_64(input: &[u8]) -> u64 {
    let len = input.len();
    if len == 0 {
        return xxh64_avalanche(read_u64_le(&KSECRET, 56) ^ read_u64_le(&KSECRET, 64));
    }
    if len <= 3 {
        let c1 = u32::from(input[0]);
        let c2 = u32::from(input[len >> 1]);
        let c3 = u32::from(input[len - 1]);
        let combined = (c1 << 16) | (c2 << 24) | c3 | ((len as u32) << 8);
        let bitflip = u64::from(read_u32_le(&KSECRET, 0) ^ read_u32_le(&KSECRET, 4));
        return xxh64_avalanche(u64::from(combined) ^ bitflip);
    }
    if len <= 8 {
        let in1 = read_u32_le(input, 0);
        let in2 = read_u32_le(input, len - 4);
        let bitflip = read_u64_le(&KSECRET, 8) ^ read_u64_le(&KSECRET, 16);
        let input64 = u64::from(in2).wrapping_add(u64::from(in1) << 32);
        return rrmxmx(input64 ^ bitflip, len as u64);
    }
    if len <= 16 {
        let bitflip1 = read_u64_le(&KSECRET, 24) ^ read_u64_le(&KSECRET, 32);
        let bitflip2 = read_u64_le(&KSECRET, 40) ^ read_u64_le(&KSECRET, 48);
        let lo = read_u64_le(input, 0) ^ bitflip1;
        let hi = read_u64_le(input, len - 8) ^ bitflip2;
        let acc = (len as u64)
            .wrapping_add(lo.swap_bytes())
            .wrapping_add(hi)
            .wrapping_add(mul128_fold64(lo, hi));
        return avalanche(acc);
    }
    if len <= 128 {
        let mut acc = (len as u64).wrapping_mul(PRIME64_1);
        if len > 32 {
            if len > 64 {
                if len > 96 {
                    acc = acc.wrapping_add(mix16b(&input[48..], &KSECRET[96..]));
                    acc = acc.wrapping_add(mix16b(&input[len - 64..], &KSECRET[112..]));
                }
                acc = acc.wrapping_add(mix16b(&input[32..], &KSECRET[64..]));
                acc = acc.wrapping_add(mix16b(&input[len - 48..], &KSECRET[80..]));
            }
            acc = acc.wrapping_add(mix16b(&input[16..], &KSECRET[32..]));
            acc = acc.wrapping_add(mix16b(&input[len - 32..], &KSECRET[48..]));
        }
        acc = acc.wrapping_add(mix16b(&input[0..], &KSECRET[0..]));
        acc = acc.wrapping_add(mix16b(&input[len - 16..], &KSECRET[16..]));
        return avalanche(acc);
    }
    if len <= 240 {
        let mut acc = (len as u64).wrapping_mul(PRIME64_1);
        let nb_rounds = len / 16;
        for i in 0..8 {
            acc = acc.wrapping_add(mix16b(&input[i * 16..], &KSECRET[i * 16..]));
        }
        acc = avalanche(acc);
        for i in 8..nb_rounds {
            acc = acc.wrapping_add(mix16b(&input[i * 16..], &KSECRET[(i - 8) * 16 + 3..]));
        }
        acc = acc.wrapping_add(mix16b(&input[len - 16..], &KSECRET[136 - 17..]));
        return avalanche(acc);
    }

    const STRIPE_LEN: usize = 64;
    const SECRET_CONSUME_RATE: usize = 8;
    const SECRET_LASTACC_START: usize = 7;
    const SECRET_MERGEACCS_START: usize = 11;
    const NB_STRIPES_PER_BLOCK: usize = (KSECRET.len() - STRIPE_LEN) / SECRET_CONSUME_RATE;
    const BLOCK_LEN: usize = STRIPE_LEN * NB_STRIPES_PER_BLOCK;

    let mut acc: [u64; 8] = [
        PRIME32_3, PRIME64_1, PRIME64_2, PRIME64_3, PRIME64_4, PRIME32_2, PRIME64_5, PRIME32_1,
    ];

    let nb_blocks = (len - 1) / BLOCK_LEN;
    for n in 0..nb_blocks {
        let block = &input[n * BLOCK_LEN..];
        for s in 0..NB_STRIPES_PER_BLOCK {
            accumulate_512(
                &mut acc,
                &block[s * STRIPE_LEN..],
                &KSECRET[s * SECRET_CONSUME_RATE..],
            );
        }
        scramble_acc(&mut acc, &KSECRET[KSECRET.len() - STRIPE_LEN..]);
    }

    let nb_stripes = ((len - 1) - (BLOCK_LEN * nb_blocks)) / STRIPE_LEN;
    let tail = &input[nb_blocks * BLOCK_LEN..];
    for s in 0..nb_stripes {
        accumulate_512(
            &mut acc,
            &tail[s * STRIPE_LEN..],
            &KSECRET[s * SECRET_CONSUME_RATE..],
        );
    }
    accumulate_512(
        &mut acc,
        &input[len - STRIPE_LEN..],
        &KSECRET[KSECRET.len() - STRIPE_LEN - SECRET_LASTACC_START..],
    );

    merge_accs(
        &acc,
        &KSECRET[SECRET_MERGEACCS_START..],
        (len as u64).wrapping_mul(PRIME64_1),
    )
}
