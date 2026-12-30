//! Host observations and comparisons. A test cannot modify the machine.
use display::Framebuffer;
use full_emulator::session::Reply;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct Sample {
    pub fields: BTreeMap<String, String>,
    pub fault: Option<String>,
    pub panel: Option<Arc<Framebuffer>>,
    pub chip: Option<Arc<[u8]>>,
    pub report: Option<Arc<[u8]>>,
}
pub(super) type Captures = BTreeMap<String, Sample>;

impl Sample {
    pub fn from_reply(r: Reply<'_>) -> Self {
        let mut fields: BTreeMap<_, _> = r
            .fields()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        let fault = r.failure().map(str::to_owned);
        fields.insert("modelStop".into(), u8::from(fault.is_some()).to_string());
        fields.insert("rows".into(), r.traffic.len().to_string());
        fields.insert("hasLCD".into(), u8::from(r.display.is_some()).to_string());
        fields.insert(
            "populated".into(),
            u8::from(r.display.is_some_and(Framebuffer::populated)).to_string(),
        );
        if let Some(serial) = r.header.lines().find_map(|l| l.strip_prefix(':')) {
            fields.insert("serial".into(), serial.into());
        }
        Self {
            fields,
            fault,
            panel: r.display.cloned().map(Arc::new),
            chip: r.chip.map(|p| Arc::from(p.into_owned())),
            report: (!r.csv.is_empty()).then(|| Arc::from(r.csv)),
        }
    }
    pub fn field(&self, key: &str) -> Result<&str, String> {
        self.fields
            .get(key)
            .map(String::as_str)
            .ok_or_else(|| format!("no field '{key}' in this reply"))
    }
    pub fn summary(&self) -> String {
        let value = |name: &str| self.fields.get(name).map_or("-", String::as_str);
        let pc = value("pc").parse::<u32>().unwrap_or(0);
        format!(
            "tick {}   PC {pc:#010x}   {}   {}x{}   scan {}   resets {}   CAN {}",
            value("tick"),
            value("phase"),
            value("width"),
            value("height"),
            value("scans"),
            value("resets"),
            value("rows")
        )
    }
    fn same_data(&self, key: &str, previous: &Self) -> Result<bool, String> {
        let missing = || format!("both replies must contain {key} data");
        match key {
            "lcd" => {
                let (a, b) = self
                    .panel
                    .as_ref()
                    .zip(previous.panel.as_ref())
                    .ok_or_else(missing)?;
                Ok(a.width == b.width && a.height == b.height && a.rgba == b.rgba)
            }
            "chip" => {
                let (a, b) = self
                    .chip
                    .as_ref()
                    .zip(previous.chip.as_ref())
                    .ok_or_else(missing)?;
                if self.field("chipFormat")? != previous.field("chipFormat")? {
                    return Err("different chip formats".into());
                }
                Ok(a == b)
            }
            "csv" => {
                let (a, b) = self
                    .report
                    .as_ref()
                    .zip(previous.report.as_ref())
                    .ok_or_else(missing)?;
                Ok(a == b)
            }
            _ => unreachable!(),
        }
    }
    pub fn check(&self, key: &str, op: &str, target: &str, prior: &Captures) -> Result<(), String> {
        let named = |name: &str| {
            prior
                .get(name)
                .ok_or_else(|| format!("unknown capture '{name}'"))
        };
        if matches!(key, "lcd" | "chip" | "csv") {
            let name = target
                .strip_prefix('@')
                .ok_or_else(|| format!("compare {key} with @capture"))?;
            let equal = self.same_data(key, named(name)?)?;
            return match op {
                "==" if equal => Ok(()),
                "!=" if !equal => Ok(()),
                "==" | "!=" => Err(format!(
                    "expected {key} {op} {target}, data {}",
                    if equal { "matched" } else { "differed" }
                )),
                _ => Err("binary comparisons accept == or !=".into()),
            };
        }
        let actual = self.field(key)?;
        let wanted = if let Some(reference) = target.strip_prefix('@') {
            let (name, field) = reference.split_once('.').unwrap_or((reference, key));
            named(name)?.field(field)?
        } else {
            target
        };
        let numbers = if key == "serial" {
            None
        } else {
            integer(actual).zip(integer(wanted))
        };
        let same = numbers.map_or(actual == wanted, |(a, b)| a == b);
        let passed = match op {
            "==" => same,
            "!=" => !same,
            "<" | ">" | "<=" | ">=" => {
                let (a, b) = numbers.ok_or_else(|| format!("{op} requires numeric values"))?;
                match op {
                    "<" => a < b,
                    ">" => a > b,
                    "<=" => a <= b,
                    _ => a >= b,
                }
            }
            _ => return Err(format!("unknown comparison '{op}'")),
        };
        if !passed {
            return Err(format!(
                "expected {key} {op} {target} ({}), got {actual}",
                wanted
            ));
        }
        Ok(())
    }
}
fn integer(value: &str) -> Option<i128> {
    if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        i128::from_str_radix(hex, 16).ok()
    } else {
        value.parse().ok()
    }
}
