//! 승리/패배 효과음. 파일 없이 메모리에서 WAV로 합성하고 `PlaySound`로 비동기 재생한다.
//! 클릭음은 없다. 메이플 소리와 겹치므로 짧고 작게 (각 1초 미만).
//! `PlaySound`는 한 번에 소리 하나만 내므로(새로 틀면 앞 소리가 끊김), 패배 때 지뢰마다 나는 펑은
//! 판마다 한 소리로 미리 섞어서 튼다.

use std::f32::consts::TAU;
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

const RATE: u32 = 22_050;
/// 이 간격 안에 고리가 닿는 지뢰들은 펑 한 번으로 묶는다
const POP_GROUP_MS: f32 = 70.0;
/// 처음 큰 펑 뒤에 이어지는 작은 펑의 최대 개수 (고급에서도 기관총 소리가 안 나게)
const MAX_POPS: usize = 8;

fn gain_of(volume: i32) -> f32 {
    volume.clamp(0, 100) as f32 / 100.0
}

/// SND_ASYNC + SND_MEMORY는 재생이 끝날 때까지 버퍼가 살아 있어야 하므로 버퍼는 static에 둔다.
fn start(wav: &[u8]) {
    unsafe {
        PlaySoundW(wav.as_ptr().cast(), std::ptr::null_mut(), SND_ASYNC | SND_MEMORY | SND_NODEFAULT);
    }
}

/// 승리 소리. `volume`은 0~100 (100 = 기본 크기). 설정은 켤 때만 읽으므로 처음 합성할 때의 크기로 굳는다.
pub fn play_win(volume: i32) {
    static WIN: OnceLock<Vec<u8>> = OnceLock::new();
    let gain = gain_of(volume);
    if gain > 0.0 {
        start(WIN.get_or_init(|| wav(&win_samples(), gain)));
    }
}

/// 패배 소리: 큰 펑 한 번 + 빨간 고리가 지뢰에 닿는 시각(`hits_ms`, 효과 시작 기준)마다 작은 펑.
pub fn play_lose(volume: i32, hits_ms: &[f32]) {
    static LOSE: Mutex<Vec<u8>> = Mutex::new(Vec::new());
    let gain = gain_of(volume);
    if gain == 0.0 {
        return;
    }
    let Ok(mut buf) = LOSE.lock() else { return };
    // 재생 중인 버퍼를 바꾸기 전에 먼저 멈춘다.
    unsafe {
        PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0);
    }
    *buf = wav(&lose_samples(&pop_times(hits_ms)), gain);
    start(&buf);
}

/// 고리가 지뢰에 닿는 시각들 → 작은 펑을 낼 시각들 (ms).
/// 처음 큰 펑과 겹치는 것은 빼고, 가까운 것끼리 묶고, 최대 MAX_POPS개.
fn pop_times(hits_ms: &[f32]) -> Vec<f32> {
    let mut hits: Vec<f32> = hits_ms.iter().copied().filter(|t| t.is_finite()).collect();
    hits.sort_by(f32::total_cmp);
    let mut pops = Vec::new();
    let mut last = 0.0;
    for t in hits {
        if t - last >= POP_GROUP_MS {
            pops.push(t);
            last = t;
        }
    }
    pops.truncate(MAX_POPS);
    pops
}

/// 승리: 도-미-솔-높은 도를 빠르게 올라가는 맑은 아르페지오 (약 0.8초)
fn win_samples() -> Vec<f32> {
    const NOTES: [f32; 4] = [523.25, 659.25, 783.99, 1046.50];
    const GAP: f32 = 0.09;
    let len = (0.8 * RATE as f32) as usize;
    let mut out = vec![0.0; len];
    for (n, &freq) in NOTES.iter().enumerate() {
        let start = (n as f32 * GAP * RATE as f32) as usize;
        // 마지막 음은 조금 더 길게 울린다
        let decay = if n == NOTES.len() - 1 { 0.22 } else { 0.12 };
        for (j, s) in out[start..].iter_mut().enumerate() {
            let t = j as f32 / RATE as f32;
            let env = attack(t) * (-t / decay).exp();
            *s += env * ((TAU * freq * t).sin() + 0.25 * (TAU * 2.0 * freq * t).sin());
        }
    }
    normalize(&mut out, 0.28);
    fade_out(&mut out);
    out
}

/// 펑 하나의 모양
struct Boom {
    /// 쿵이 떨어지는 주파수 (시작 → 끝, Hz)
    from_hz: f32,
    to_hz: f32,
    /// 쿵과 잡음이 줄어드는 빠르기 (초)
    thump_decay: f32,
    burst_decay: f32,
    /// 소리 길이 (초)
    len: f32,
    level: f32,
}

/// 처음 터지는 큰 펑: 140Hz에서 45Hz로 떨어지는 쿵 + 거친 잡음
const BIG: Boom = Boom { from_hz: 140.0, to_hz: 45.0, thump_decay: 0.18, burst_decay: 0.07, len: 0.55, level: 1.0 };
/// 고리가 지뢰에 닿을 때의 작은 펑: 더 높고 짧게
const SMALL: Boom = Boom { from_hz: 220.0, to_hz: 80.0, thump_decay: 0.07, burst_decay: 0.035, len: 0.2, level: 0.5 };

/// `out`의 `at`초 자리부터 펑 하나를 더한다.
fn add_boom(out: &mut [f32], at: f32, boom: &Boom, level: f32, rng: &mut fastrand::Rng) {
    let start = (at * RATE as f32) as usize;
    let len = ((boom.len * RATE as f32) as usize).min(out.len().saturating_sub(start));
    let (mut phase, mut low) = (0.0f32, 0.0f32);
    for j in 0..len {
        let t = j as f32 / RATE as f32;
        let freq = boom.to_hz + (boom.from_hz - boom.to_hz) * (-t / 0.08).exp();
        phase += TAU * freq / RATE as f32;
        let thump = phase.sin() * (-t / boom.thump_decay).exp();
        // 잡음을 한 번 걸러(저역 통과) 거친 "펑"
        low += 0.18 * (rng.f32() * 2.0 - 1.0 - low);
        let burst = low * (-t / boom.burst_decay).exp();
        // 펑마다 끝을 살짝 줄여 다음 소리와 이어질 때 '틱'이 없게
        let tail = ((len - j) as f32 / (0.01 * RATE as f32)).min(1.0);
        out[start + j] += level * attack(t) * tail * (thump + 1.6 * burst);
    }
}

/// 패배: 큰 펑 + `pops_ms` 시각마다 점점 작아지는 작은 펑 (펑 퍼퍼펑 퍼펑)
fn lose_samples(pops_ms: &[f32]) -> Vec<f32> {
    let last = pops_ms.last().map_or(0.0, |ms| ms / 1000.0 + SMALL.len);
    let len = (last.max(BIG.len) * RATE as f32) as usize;
    let mut out = vec![0.0; len];
    let mut rng = fastrand::Rng::with_seed(7);
    add_boom(&mut out, 0.0, &BIG, BIG.level, &mut rng);
    for (k, &ms) in pops_ms.iter().enumerate() {
        let level = SMALL.level * 0.88f32.powi(k as i32);
        add_boom(&mut out, ms / 1000.0, &SMALL, level, &mut rng);
    }
    normalize(&mut out, 0.38);
    fade_out(&mut out);
    out
}

/// 시작할 때 '틱' 소리가 나지 않게 3ms 동안 키운다.
fn attack(t: f32) -> f32 {
    (t / 0.003).min(1.0)
}

/// 끝날 때 '틱' 소리가 나지 않게 마지막 10ms 동안 줄인다.
fn fade_out(samples: &mut [f32]) {
    let n = ((0.01 * RATE as f32) as usize).min(samples.len());
    let len = samples.len();
    for (k, s) in samples[len - n..].iter_mut().enumerate() {
        *s *= 1.0 - (k + 1) as f32 / n as f32;
    }
}

fn normalize(samples: &mut [f32], peak: f32) {
    let max = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if max > 0.0 {
        for s in samples {
            *s *= peak / max;
        }
    }
}

/// -1..1 소리 × `gain` → 16비트 모노 PCM WAV 파일 바이트
fn wav(samples: &[f32], gain: f32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt 블록 크기
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // 모노
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes()); // 초당 바이트
    out.extend_from_slice(&2u16.to_le_bytes()); // 샘플당 바이트
    out.extend_from_slice(&16u16.to_le_bytes()); // 비트
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        let v = ((s * gain).clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_short_quiet_and_click_free() {
        // 고급에서 고리가 가장 먼 칸까지 닿는 시각이 600ms
        let pops = pop_times(&[0.0, 30.0, 120.0, 150.0, 300.0, 600.0]);
        for samples in [win_samples(), lose_samples(&[]), lose_samples(&pops)] {
            assert!(samples.len() < RATE as usize, "1초 미만");
            let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(peak > 0.1 && peak <= 0.4, "peak {peak}");
            assert!(samples[0].abs() < 0.01 && samples.last().unwrap().abs() < 0.01);
        }
    }

    #[test]
    fn close_hits_make_one_pop() {
        // 큰 펑과 겹치는 0·30ms는 빠지고, 120·150은 하나로, 순서가 섞여 들어와도 정렬
        assert_eq!(pop_times(&[150.0, 0.0, 30.0, 120.0, 300.0]), vec![120.0, 300.0]);
        assert!(pop_times(&[]).is_empty());
        let many: Vec<f32> = (0..99).map(|i| i as f32 * 6.0).collect();
        assert_eq!(pop_times(&many).len(), MAX_POPS);
    }

    #[test]
    fn wav_header_matches_data() {
        let bytes = wav(&[0.0, 0.5, -0.5], 1.0);
        assert_eq!(bytes.len(), 44 + 6);
        let sample = |b: &[u8]| i16::from_le_bytes(b[46..48].try_into().unwrap());
        assert_eq!(sample(&wav(&[0.0, 0.5], 0.5)), sample(&wav(&[0.0, 0.25], 1.0)));
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 36 + 6);
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 6);
    }
}

