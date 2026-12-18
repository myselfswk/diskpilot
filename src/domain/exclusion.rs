use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::error::{DiskPilotError, Result};

/// Type of user-defined scan exclusion rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExclusionType {
    ExactPath,
    Pattern,
}

impl ExclusionType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExactPath => "exact_path",
            Self::Pattern => "pattern",
        }
    }
}

impl fmt::Display for ExclusionType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ExclusionType {
    type Err = DiskPilotError;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "exact_path" => Ok(Self::ExactPath),
            "pattern" => Ok(Self::Pattern),
            other => Err(DiskPilotError::Validation(format!(
                "invalid exclusion type: {other}"
            ))),
        }
    }
}

/// A persisted scan exclusion rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanExclusion {
    pub id: Uuid,
    pub value: String,
    pub exclusion_type: ExclusionType,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
    pub description: Option<String>,
}

impl ScanExclusion {
    /// Construct a validated exclusion rule.
    pub fn new(
        value: String,
        exclusion_type: ExclusionType,
        enabled: bool,
        description: Option<String>,
    ) -> Result<Self> {
        let exclusion = Self {
            id: Uuid::new_v4(),
            value,
            exclusion_type,
            enabled,
            created_at: Utc::now(),
            description,
        };
        exclusion.validate()?;
        Ok(exclusion)
    }

    /// Validate exclusion invariants.
    pub fn validate(&self) -> Result<()> {
        if self.value.trim().is_empty() {
            return Err(DiskPilotError::Validation(
                "exclusion value cannot be empty".to_owned(),
            ));
        }
        Ok(())
    }
}
