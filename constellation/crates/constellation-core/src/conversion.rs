use serde::Serialize;
use std::fmt;
#[derive(Clone, Debug, Serialize)]
pub struct Issue {
    severity: &'static str,
    code: &'static str,
    location: String,
    field: String,
    resolution: String,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct ConversionReport {
    pub issues: Vec<Issue>,
}
impl ConversionReport {
    pub fn reject(
        &mut self,
        code: &'static str,
        location: &str,
        field: &str,
        resolution: impl Into<String>,
    ) {
        self.issues.push(Issue {
            severity: "error",
            code,
            location: location.into(),
            field: field.into(),
            resolution: resolution.into(),
        })
    }
    pub fn finish(self) -> anyhow::Result<()> {
        if self.issues.is_empty() {
            Ok(())
        } else {
            Err(self.into())
        }
    }
}
impl fmt::Display for ConversionReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} conversion issues", self.issues.len())?;
        for i in self.issues.iter().take(100) {
            write!(f, "\n{} {} — {}", i.location, i.field, i.resolution)?
        }
        Ok(())
    }
}
impl std::error::Error for ConversionReport {}
