use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use bevy::window::RawHandleWrapper;
use bevy::winit::{EventLoopProxy, WakeUp};
use bevy_egui::egui;
use raw_window_handle::RawWindowHandle;
use windows_sys::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};

use crate::step_export::PreparedStep;
use crate::ui::resources::Tree;

pub(super) struct StepExportPanel {
    scale: f64,
    curved: bool,
    tolerance_mm: f64,
    report: Option<String>,
    pending: Option<Receiver<Result<(PathBuf, Option<String>), String>>>,
    status: Option<Result<PathBuf, String>>,
}

impl Default for StepExportPanel {
    fn default() -> Self {
        Self {
            scale: 20.0,
            curved: false,
            tolerance_mm: 0.01,
            report: None,
            pending: None,
            status: None,
        }
    }
}

impl StepExportPanel {
    pub(super) fn preview_tolerance(&self) -> f64 {
        self.tolerance_mm
    }
    pub(super) fn quality_label(&self) -> Option<String> {
        self.report.clone()
    }
    pub(super) fn set_scale(&mut self, scale: f64) {
        self.scale = scale;
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui) -> bool {
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Ok(result) => {
                    self.status = Some(result.map(|(path, report)| {
                        self.report = report;
                        path
                    }));
                    self.pending = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.status = Some(Err("The STEP export stopped unexpectedly.".into()));
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }

        let requested = ui
            .add_enabled_ui(self.pending.is_none(), |ui| {
                ui.checkbox(&mut self.curved, "Curved STEP (experimental)")
                    .on_hover_text("Supports a two-sphere blend or a transverse cylinder/plate blend with separate mounting holes. Other supported shapes export analytically.");
                if self.curved {
                    ui.horizontal(|ui| {
                        ui.label("Tolerance");
                        ui.add(egui::DragValue::new(&mut self.tolerance_mm)
                            .range(0.00001..=1.0).speed(0.001).suffix(" mm"));
                    });
                }
                ui.button("Export STEP…")
                    .on_hover_text("Save CAD solids as STEP AP242. Curved mode supports a two-sphere blend or a supported mounting plate; other SDF blends remain unsupported.")
                    .clicked()
            })
            .inner;
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Exporting STEP…");
            });
        } else if let Some(status) = &self.status {
            match status {
                Ok(path) => {
                    let file = path.file_name().unwrap_or(path.as_os_str());
                    ui.label(format!("Saved {}", file.to_string_lossy()))
                        .on_hover_text(path.display().to_string());
                    if let Some(report) = &self.report {
                        ui.small(report);
                    }
                }
                Err(error) => {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
            }
        }
        requested
    }

    pub(super) fn start(
        &mut self,
        tree: &Tree,
        window: Option<&RawHandleWrapper>,
        event_loop: &EventLoopProxy<WakeUp>,
    ) {
        self.report = None;
        let prepared = match if self.curved {
            PreparedStep::curved(tree, self.scale, self.tolerance_mm)
        } else {
            PreparedStep::new(tree, self.scale)
        } {
            Ok(prepared) => prepared,
            Err(error) => {
                self.status = Some(Err(error));
                return;
            }
        };
        let path = match choose_path(window) {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => {
                self.status = Some(Err(error));
                return;
            }
        };

        let (sender, receiver) = mpsc::channel();
        let event_loop = event_loop.clone();
        match std::thread::Builder::new()
            .name("step-export".into())
            .spawn(move || {
                let result = prepared.write_with_report(&path).map(|report| {
                    (
                        path,
                        report.as_ref().map(crate::step_export::report_summary),
                    )
                });
                let _ = sender.send(result);
                let _ = event_loop.send_event(WakeUp);
            }) {
            Ok(_) => {
                self.status = None;
                self.pending = Some(receiver);
            }
            Err(error) => self.status = Some(Err(format!("Could not start STEP export: {error}"))),
        }
    }
}

fn choose_path(window: Option<&RawHandleWrapper>) -> Result<Option<PathBuf>, String> {
    let Some(RawWindowHandle::Win32(window)) = window.map(|window| window.window_handle) else {
        return Err("The FieldForge window is unavailable.".into());
    };

    let filter: Vec<u16> = "STEP files (*.step;*.stp)\0*.step;*.stp\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "Export STEP\0".encode_utf16().collect();
    let extension: Vec<u16> = "step\0".encode_utf16().collect();
    let mut file = vec![0_u16; 32_768];
    for (slot, character) in file.iter_mut().zip("fieldforge.step".encode_utf16()) {
        *slot = character;
    }

    // OPENFILENAMEW is a C struct whose unused fields must be null or zero.
    let mut dialog: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    dialog.hwndOwner = window.hwnd.get() as _;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.nFilterIndex = 1;
    dialog.lpstrFile = file.as_mut_ptr();
    dialog.nMaxFile = file.len() as u32;
    dialog.lpstrTitle = title.as_ptr();
    dialog.lpstrDefExt = extension.as_ptr();
    dialog.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

    // The owner and UTF-16 buffers remain valid throughout this synchronous call.
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(None),
            code => Err(format!(
                "Could not open the save dialog (Windows error {code:#x})."
            )),
        };
    }
    let length = file
        .iter()
        .position(|&character| character == 0)
        .unwrap_or(file.len());
    Ok(Some(PathBuf::from(OsString::from_wide(&file[..length]))))
}
