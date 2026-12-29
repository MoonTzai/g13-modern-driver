//! Real-time system audio spectrum analyzer via Windows WASAPI Loopback + pure-Rust 256-pt FFT.
//! Captures whatever audio is playing on the default Windows playback device (NetEase, QQ Music,
//! Spotify, Bilibili, games, etc.) and outputs 20 smoothed logarithmic frequency bands (0..=100)
//! for 30-60 FPS visualization on the 160x43 G13 LCD!

use std::f32::consts::PI;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use tracing::warn;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

pub const SPECTRUM_BANDS: usize = 20;
const FFT_N: usize = 256;

#[derive(Debug, Clone)]
pub struct AudioSpectrum {
    /// 20 logarithmic bands, each normalized to 0..=100.
    pub bands: [u8; SPECTRUM_BANDS],
    /// True when non-silent audio is actively playing.
    pub active: bool,
}

impl Default for AudioSpectrum {
    fn default() -> Self {
        Self {
            bands: [0u8; SPECTRUM_BANDS],
            active: false,
        }
    }
}

pub fn spawn_audio_spectrum(shared: Arc<Mutex<AudioSpectrum>>) {
    thread::spawn(move || loop {
        if let Err(e) = run_wasapi_loopback(&shared) {
            warn!("WASAPI audio loopback interrupted ({e}); retrying in 3s...");
        }
        // Decay bars to 0 while disconnected
        if let Ok(mut s) = shared.lock() {
            s.bands = [0; SPECTRUM_BANDS];
            s.active = false;
        }
        thread::sleep(Duration::from_secs(3));
    });
}

fn run_wasapi_loopback(shared: &Arc<Mutex<AudioSpectrum>>) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let res = run_wasapi_inner(shared);
    unsafe {
        CoUninitialize();
    }
    res
}

fn run_wasapi_inner(shared: &Arc<Mutex<AudioSpectrum>>) -> windows::core::Result<()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;

        let mix_fmt_ptr = audio_client.GetMixFormat()?;
        if mix_fmt_ptr.is_null() {
            return Ok(());
        }
        let fmt: WAVEFORMATEX = *mix_fmt_ptr;
        let channels = fmt.nChannels.max(1) as usize;
        let bits = fmt.wBitsPerSample;
        let is_float = fmt.wFormatTag == 3 || (fmt.wFormatTag == 0xFFFE && bits == 32);

        // 40ms buffer in 100ns units
        let hns_buf = 400_000i64;
        let init_res = audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            hns_buf,
            0,
            mix_fmt_ptr,
            None,
        );
        CoTaskMemFree(Some(mix_fmt_ptr as *const core::ffi::c_void));
        init_res?;

        let capture: IAudioCaptureClient = audio_client.GetService()?;
        audio_client.Start()?;

        let mut ring = [0.0f32; FFT_N];
        let mut ring_pos = 0usize;
        let mut smooth = [0.0f32; SPECTRUM_BANDS];
        let mut silent_ticks = 0u32;

        // Precompute Hann window
        let mut hann = [0.0f32; FFT_N];
        for i in 0..FFT_N {
            hann[i] = 0.5 * (1.0 - (2.0 * PI * (i as f32) / ((FFT_N - 1) as f32)).cos());
        }

        loop {
            thread::sleep(Duration::from_millis(20));
            let mut got_audio = false;

            loop {
                let pkt_len = capture.GetNextPacketSize()?;
                if pkt_len == 0 {
                    break;
                }
                let mut data_ptr: *mut u8 = std::ptr::null_mut();
                let mut num_frames = 0u32;
                let mut flags = 0u32;
                capture.GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)?;

                let is_silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0;
                if !is_silent && !data_ptr.is_null() && num_frames > 0 {
                    got_audio = true;
                    let frames = num_frames as usize;
                    if is_float && bits == 32 {
                        let fptr = data_ptr as *const f32;
                        for f in 0..frames {
                            let mut mono = 0.0f32;
                            for c in 0..channels {
                                mono += *fptr.add(f * channels + c);
                            }
                            ring[ring_pos] = mono / (channels as f32);
                            ring_pos = (ring_pos + 1) & (FFT_N - 1);
                        }
                    } else if bits == 16 {
                        let iptr = data_ptr as *const i16;
                        for f in 0..frames {
                            let mut mono = 0.0f32;
                            for c in 0..channels {
                                mono += (*iptr.add(f * channels + c) as f32) / 32768.0;
                            }
                            ring[ring_pos] = mono / (channels as f32);
                            ring_pos = (ring_pos + 1) & (FFT_N - 1);
                        }
                    }
                }
                capture.ReleaseBuffer(num_frames)?;
            }

            if got_audio {
                silent_ticks = 0;
                let mut re = [0.0f32; FFT_N];
                let mut im = [0.0f32; FFT_N];
                for i in 0..FFT_N {
                    let s = ring[(ring_pos + i) & (FFT_N - 1)];
                    re[i] = s * hann[i];
                }
                fft_radix2(&mut re, &mut im);

                // Map bins 1..120 logarithmically into 20 visual bands
                let bin_edges: [usize; SPECTRUM_BANDS + 1] = [
                    1, 2, 3, 4, 5, 6, 8, 10, 12, 15, 19, 24, 30, 38, 47, 58, 70, 84, 98, 112, 127,
                ];
                let mut out_bands = [0u8; SPECTRUM_BANDS];
                let mut max_val = 0u8;

                for b in 0..SPECTRUM_BANDS {
                    let start = bin_edges[b];
                    let end = bin_edges[b + 1].max(start + 1).min(FFT_N / 2);
                    let mut peak = 0.0f32;
                    for k in start..end {
                        let mag = (re[k] * re[k] + im[k] * im[k]).sqrt();
                        if mag > peak {
                            peak = mag;
                        }
                    }
                    // Perceptual dB-like compression + gentle high-frequency boost
                    let boost = 1.0 + (b as f32) * 0.06;
                    let scaled = ((peak * boost * 14.0).ln_1p() * 34.0).clamp(0.0, 100.0);
                    // Fast attack, smooth falloff
                    if scaled >= smooth[b] {
                        smooth[b] = smooth[b] * 0.35 + scaled * 0.65;
                    } else {
                        smooth[b] = (smooth[b] - 6.5).max(scaled).max(0.0);
                    }
                    let v = smooth[b].round() as u8;
                    out_bands[b] = v;
                    if v > max_val {
                        max_val = v;
                    }
                }

                if let Ok(mut st) = shared.lock() {
                    st.bands = out_bands;
                    st.active = max_val > 2;
                }
            } else {
                silent_ticks = silent_ticks.saturating_add(1);
                let mut out_bands = [0u8; SPECTRUM_BANDS];
                let mut any = false;
                for b in 0..SPECTRUM_BANDS {
                    smooth[b] = (smooth[b] - 8.0).max(0.0);
                    let v = smooth[b].round() as u8;
                    out_bands[b] = v;
                    if v > 0 {
                        any = true;
                    }
                }
                if let Ok(mut st) = shared.lock() {
                    st.bands = out_bands;
                    st.active = any && silent_ticks < 25;
                }
            }
        }
    }
}

/// Compact in-place radix-2 Cooley-Tukey FFT (`FFT_N = 256`).
fn fft_radix2(re: &mut [f32; FFT_N], im: &mut [f32; FFT_N]) {
    let mut j = 0usize;
    for i in 1..FFT_N {
        let mut bit = FFT_N >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= FFT_N {
        let ang = -2.0 * PI / (len as f32);
        let wlen_re = ang.cos();
        let wlen_im = ang.sin();
        let half = len >> 1;
        let mut i = 0usize;
        while i < FFT_N {
            let mut w_re = 1.0f32;
            let mut w_im = 0.0f32;
            for k in 0..half {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let v_re = re[i + k + half] * w_re - im[i + k + half] * w_im;
                let v_im = re[i + k + half] * w_im + im[i + k + half] * w_re;
                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + half] = u_re - v_re;
                im[i + k + half] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
            i += len;
        }
        len <<= 1;
    }
}
