//! New-file exports for both command-line modes. CAN is streamed in
//! session mode and buffered in batch mode. Export a batch screen only
//! after the observation succeeds, keeping diagnostic reports on stops.
use super::PathBuf;
use crate::output;
use full_emulator::Bench;
use images::Encoding;

#[derive(Default)]
pub(super) struct Reports {
    pub artifacts: Option<PathBuf>,
    pub frame: Option<PathBuf>,
    pub events: Option<PathBuf>,
    pub can: Option<PathBuf>,
    pub mmio: Option<PathBuf>,
    pub lighting: Option<PathBuf>,
    pub pwm: Option<PathBuf>,
    pub chip_log: Option<PathBuf>,
    pub chip: Vec<(Encoding, PathBuf)>,
    pub data: Option<PathBuf>,
}
impl Reports {
    pub fn devices(&self, b: &Bench) -> Result<(), String> {
        if let Some(path) = &self.events {
            output::event_report(b, path).map_err(|e| format!("event report: {e}"))?
        }
        if let Some(path) = &self.mmio {
            output::mmio(b, path).map_err(|e| format!("MMIO export: {e}"))?
        }
        if let Some(path) = &self.lighting {
            output::lighting(b, path).map_err(|e| format!("LED report: {e}"))?
        }
        if let Some(path) = &self.pwm {
            output::pwm(b, path).map_err(|e| format!("PWM export: {e}"))?
        }
        Ok(())
    }
    pub fn storage(&self, b: &Bench, announce: bool) -> Result<(), String> {
        if let Some(path) = &self.chip_log {
            output::eeprom_report(b, path).map_err(|e| format!("EEPROM timing report: {e}"))?
        }
        if let Some(path) = &self.data {
            output::save_data(b, path).map_err(|e| format!("virtual data flash snapshot: {e}"))?
        }
        for &(format, ref path) in &self.chip {
            output::save_chip(b, format, path)
                .map_err(|e| format!("virtual EEPROM snapshot: {e}"))?;
            if announce {
                println!(
                    "EEPROM Saved committed {format:?} words at tick {}",
                    b.machine.cycles()
                );
                if let Some(end) = b.machine.board().eeprom().busy_until() {
                    println!(
                        "EEPROM Pending operation due at tick {end} is absent from the saved copy"
                    );
                }
            }
        }
        Ok(())
    }
    pub fn screen(&self, b: &Bench) -> Result<(), String> {
        if let Some(path) = &self.frame {
            let screen = b.display.as_ref().ok_or("no active scanout to export")?;
            output::screen(screen, path).map_err(|e| format!("frame export: {e}"))?
        }
        Ok(())
    }
}
