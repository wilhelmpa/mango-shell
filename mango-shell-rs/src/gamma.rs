use smithay_client_toolkit::reexports::client::globals::GlobalList;
use smithay_client_toolkit::reexports::client::protocol::wl_output;
use smithay_client_toolkit::reexports::client::{Proxy, QueueHandle};
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::{Seek, SeekFrom, Write};
use std::os::unix::io::AsFd;
use std::path::PathBuf;
use wayland_protocols_wlr::gamma_control::v1::client::{
    zwlr_gamma_control_manager_v1::ZwlrGammaControlManagerV1,
    zwlr_gamma_control_v1::ZwlrGammaControlV1,
};

struct GammaOutput {
    control: ZwlrGammaControlV1,
    ramp_size: u32,
}

pub struct GammaManager {
    manager: Option<ZwlrGammaControlManagerV1>,
    outputs: HashMap<u32, GammaOutput>,
    pub enabled: bool,
    pub temp_k: u32,
}

impl GammaManager {
    pub fn bind<S>(globals: &GlobalList, qh: &QueueHandle<S>, enabled: bool, temp_k: u32) -> Self
    where
        S: wayland_client::Dispatch<ZwlrGammaControlManagerV1, ()> + 'static,
    {
        let manager = globals.bind::<ZwlrGammaControlManagerV1, _, _>(qh, 1..=1, ()).ok();
        Self {
            manager,
            outputs: HashMap::new(),
            enabled,
            temp_k: temp_k.clamp(2500, 6500),
        }
    }

    pub fn add_output<S>(&mut self, output: &wl_output::WlOutput, qh: &QueueHandle<S>)
    where
        S: wayland_client::Dispatch<ZwlrGammaControlV1, u32> + 'static,
    {
        let Some(ref mgr) = self.manager else {
            return;
        };
        let oid = output.id().protocol_id();
        if self.outputs.contains_key(&oid) {
            return;
        }
        let control = mgr.get_gamma_control(output, qh, oid);
        self.outputs.insert(
            oid,
            GammaOutput {
                control,
                ramp_size: 0,
            },
        );
    }

    pub fn remove_output(&mut self, oid: u32) {
        if let Some(go) = self.outputs.remove(&oid) {
            go.control.destroy();
        }
    }

    pub fn on_gamma_size(&mut self, oid: u32, size: u32) {
        if let Some(go) = self.outputs.get_mut(&oid) {
            go.ramp_size = size;
            if self.enabled {
                let (r, g, b) = kelvin_to_rgb_mul(self.temp_k);
                let _ = write_gamma_ramp(&go.control, size, oid, r, g, b);
            }
        }
    }

    pub fn on_failed(&mut self, oid: u32) {
        self.remove_output(oid);
    }

    pub fn set_state(&mut self, enabled: bool, temp_k: u32) {
        self.enabled = enabled;
        self.temp_k = temp_k.clamp(2500, 6500);
        let (r, g, b) = if self.enabled {
            kelvin_to_rgb_mul(self.temp_k)
        } else {
            (1.0, 1.0, 1.0)
        };
        for (&oid, go) in &self.outputs {
            if go.ramp_size > 1 {
                let _ = write_gamma_ramp(&go.control, go.ramp_size, oid, r, g, b);
            }
        }
    }
}

pub fn kelvin_to_rgb_mul(kelvin: u32) -> (f32, f32, f32) {
    let k = kelvin.clamp(2500, 6500);
    if k >= 6500 {
        return (1.0, 1.0, 1.0);
    }
    let temp = (k as f64) / 100.0;
    let r = if temp <= 66.0 {
        255.0
    } else {
        (329.698727446 * (temp - 60.0).powf(-0.1332047592)).clamp(0.0, 255.0)
    };
    let g = if temp <= 66.0 {
        (99.4708025861 * temp.ln() - 161.1195681661).clamp(0.0, 255.0)
    } else {
        (288.1221695283 * (temp - 60.0).powf(-0.0755148492)).clamp(0.0, 255.0)
    };
    let b = if temp >= 66.0 {
        255.0
    } else if temp <= 19.0 {
        0.0
    } else {
        (138.5177312231 * (temp - 10.0).ln() - 305.0447927307).clamp(0.0, 255.0)
    };
    (
        (r / 255.0) as f32,
        (g / 255.0) as f32,
        (b / 255.0) as f32,
    )
}

fn write_gamma_ramp(
    control: &ZwlrGammaControlV1,
    size: u32,
    oid: u32,
    r_mul: f32,
    g_mul: f32,
    b_mul: f32,
) -> std::io::Result<()> {
    if size <= 1 {
        return Ok(());
    }
    let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    let path = PathBuf::from(rt).join(format!("mango-gamma-{}-{}.bin", std::process::id(), oid));
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)?;
    let _ = std::fs::remove_file(&path);

    let denom = (size - 1) as f32;
    let total_bytes = (size as usize) * 3 * 2;
    let mut buf = Vec::with_capacity(total_bytes);
    for mul in [r_mul, g_mul, b_mul] {
        for i in 0..size {
            let lin = (i as f32) / denom;
            let v = (lin * mul.clamp(0.0, 1.0) * 65535.0)
                .round()
                .clamp(0.0, 65535.0) as u16;
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }
    file.write_all(&buf)?;
    file.flush()?;
    file.seek(SeekFrom::Start(0))?;
    control.set_gamma(file.as_fd());
    Ok(())
}
