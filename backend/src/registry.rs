//! Dynamic programme and regulation catalogues for CBIT IQPS.
//!
//! Provides extensible registries for academic programmes (branches) and regulations,
//! separating canonical identifiers from official display names, supporting aliases,
//! and allowing administrators to configure or add programmes/regulations without code recompilation.

use color_eyre::eyre::{eyre, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

/// Configuration entry for an academic programme (branch/department) at CBIT.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProgrammeConfig {
    /// Canonical branch code (e.g. "CSE", "AI&DS", "MCA")
    pub code: String,
    /// Official programme name (e.g. "Computer Science and Engineering")
    pub name: String,
    /// Known aliases or legacy shorthand abbreviations (e.g. ["AIDS"] for "AI&DS")
    #[serde(default)]
    pub aliases: Vec<String>,
}

/// Configuration entry for an academic regulation at CBIT.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegulationConfig {
    /// Canonical regulation code (e.g. "R22", "R20", "R18")
    pub code: String,
    /// Official title of the regulation (e.g. "CBIT Autonomous Academic Regulation 2022")
    pub name: String,
    /// Calendar year from which the regulation took effect
    #[serde(default)]
    pub effective_year: Option<i32>,
    /// Recognized aliases or alternate representations (e.g. ["2022", "REG-22"])
    #[serde(default)]
    pub aliases: Vec<String>,
}

/// Errors resulting from configuration validation in academic registries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryValidationError {
    EmptyRegistry(&'static str),
    DuplicateCanonicalCode {
        code: String,
        registry: &'static str,
    },
    AliasCollision {
        alias: String,
        existing_owner: String,
        attempted_owner: String,
        registry: &'static str,
    },
    AliasCollidesWithCanonical {
        alias: String,
        canonical_owner: String,
        registry: &'static str,
    },
}

impl std::fmt::Display for RegistryValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RegistryValidationError::EmptyRegistry(reg) => {
                write!(f, "Catalogue registry '{}' cannot be empty.", reg)
            }
            RegistryValidationError::DuplicateCanonicalCode { code, registry } => {
                write!(
                    f,
                    "Duplicate canonical code '{}' detected in {} catalogue.",
                    code, registry
                )
            }
            RegistryValidationError::AliasCollision {
                alias,
                existing_owner,
                attempted_owner,
                registry,
            } => {
                write!(
                    f,
                    "Alias collision in {} catalogue: alias '{}' is already assigned to '{}', cannot be assigned to '{}'.",
                    registry, alias, existing_owner, attempted_owner
                )
            }
            RegistryValidationError::AliasCollidesWithCanonical {
                alias,
                canonical_owner,
                registry,
            } => {
                write!(
                    f,
                    "Alias collision in {} catalogue: alias '{}' collides with canonical identifier '{}'.",
                    registry, alias, canonical_owner
                )
            }
        }
    }
}

impl std::error::Error for RegistryValidationError {}

/// In-memory registry of validated academic programmes (branches).
#[derive(Debug, Clone)]
pub struct BranchRegistry {
    programmes: Vec<ProgrammeConfig>,
    /// Lookup table mapping uppercase(code | alias) -> canonical uppercase code
    canonical_map: HashMap<String, String>,
}

impl BranchRegistry {
    /// Creates a registry initialized with default verified CBIT programmes.
    pub fn default_cbit() -> Self {
        let default_progs = vec![
            ProgrammeConfig {
                code: "CIVIL".into(),
                name: "Civil Engineering".into(),
                aliases: vec!["CIV".into()],
            },
            ProgrammeConfig {
                code: "MECH".into(),
                name: "Mechanical Engineering".into(),
                aliases: vec!["MECHANICAL".into()],
            },
            ProgrammeConfig {
                code: "EEE".into(),
                name: "Electrical & Electronics Engineering".into(),
                aliases: vec![
                    "ELECTRICAL AND ELECTRONICS ENGINEERING".into(),
                    "ELECTRICAL & ELECTRONICS ENGINEERING".into(),
                ],
            },
            ProgrammeConfig {
                code: "ECE".into(),
                name: "Electronics & Communications Engineering".into(),
                aliases: vec![
                    "ELECTRONICS AND COMMUNICATION ENGINEERING".into(),
                    "ELECTRONICS & COMMUNICATION ENGINEERING".into(),
                    "ELECTRONICS & COMMUNICATIONS ENGINEERING".into(),
                ],
            },
            ProgrammeConfig {
                code: "CSE".into(),
                name: "Computer Science & Engineering".into(),
                aliases: vec![
                    "COMP".into(),
                    "COMPUTER SCIENCE".into(),
                    "COMPUTER SCIENCE AND ENGINEERING".into(),
                    "COMPUTER SCIENCE & ENGINEERING".into(),
                ],
            },
            ProgrammeConfig {
                code: "CSM".into(),
                name: "CSE (Artificial Intelligence & Machine Learning)".into(),
                aliases: vec![
                    "AI&ML".into(),
                    "AI & ML".into(),
                    "AIML".into(),
                    "CSE-AIML".into(),
                    "CSE(AIML)".into(),
                    "CSE (AIML)".into(),
                    "CSE-AI&ML".into(),
                    "CSE (AI&ML)".into(),
                    "CSE (AI & ML)".into(),
                ],
            },
            ProgrammeConfig {
                code: "CET".into(),
                name: "CSE (IoT & Cyber Security including Blockchain Technology)".into(),
                aliases: vec![
                    "CSE-IOT".into(),
                    "IOT".into(),
                    "CSE(IOT)".into(),
                    "CSE (IOT)".into(),
                    "CSE-CET".into(),
                    "CS-IOT".into(),
                    "CSIOT".into(),
                    "CSBCT".into(),
                    "CSE(IOT, CSBCT)".into(),
                    "CSE (IoT, CSBCT)".into(),
                    "CSE(IOT & CSBCT)".into(),
                    "CSE (IoT & CSBCT)".into(),
                ],
            },
            ProgrammeConfig {
                code: "IT".into(),
                name: "Information Technology".into(),
                aliases: vec!["INFO TECH".into(), "INFOTECH".into()],
            },
            ProgrammeConfig {
                code: "AIDS".into(),
                name: "Artificial Intelligence & Data Science".into(),
                aliases: vec![
                    "AI&DS".into(),
                    "AI & DS".into(),
                    "AI AND DS".into(),
                    "AI-DS".into(),
                    "AD".into(),
                    "AI_DS".into(),
                    "ARTIFICIAL INTELLIGENCE & DATA SCIENCE".into(),
                    "ARTIFICIAL INTELLIGENCE AND DATA SCIENCE".into(),
                ],
            },
            ProgrammeConfig {
                code: "CHEM".into(),
                name: "Chemical Engineering".into(),
                aliases: vec!["CHE".into(), "CHEMICAL".into()],
            },
            ProgrammeConfig {
                code: "BIOTECH".into(),
                name: "Biotechnology".into(),
                aliases: vec!["BIO".into(), "BT".into()],
            },
        ];
        Self::from_programmes(default_progs)
            .expect("Default CBIT programmes catalogue must be valid")
    }

    /// Builds a registry from a list of programme configurations with strict validation.
    ///
    /// Validates:
    /// - Registry is not empty
    /// - All canonical codes are strictly unique
    /// - No alias collides with an existing canonical code of another programme
    /// - No alias is claimed by multiple programmes
    pub fn from_programmes(
        programmes: Vec<ProgrammeConfig>,
    ) -> Result<Self, RegistryValidationError> {
        if programmes.is_empty() {
            return Err(RegistryValidationError::EmptyRegistry("programmes"));
        }

        let mut canonical_map = HashMap::new();
        let mut canonical_owners = HashMap::new();

        // Pass 1: register all canonical codes and ensure uniqueness
        for p in &programmes {
            let canonical = p.code.trim().to_uppercase();
            if canonical_owners.contains_key(&canonical) {
                return Err(RegistryValidationError::DuplicateCanonicalCode {
                    code: p.code.clone(),
                    registry: "programmes",
                });
            }
            canonical_owners.insert(canonical.clone(), p.code.clone());
            canonical_map.insert(canonical.clone(), canonical.clone());
        }

        // Pass 2: register aliases, ensuring no collision with canonical codes or other aliases
        for p in &programmes {
            let canonical = p.code.trim().to_uppercase();
            for alias in &p.aliases {
                let trimmed_alias = alias.trim().to_uppercase();
                if trimmed_alias.is_empty() {
                    continue;
                }
                if let Some(owner) = canonical_owners.get(&trimmed_alias) {
                    if owner.trim().to_uppercase() != canonical {
                        return Err(RegistryValidationError::AliasCollidesWithCanonical {
                            alias: alias.clone(),
                            canonical_owner: owner.clone(),
                            registry: "programmes",
                        });
                    }
                }
                if let Some(existing_canonical) = canonical_map.get(&trimmed_alias) {
                    if existing_canonical != &canonical {
                        return Err(RegistryValidationError::AliasCollision {
                            alias: alias.clone(),
                            existing_owner: existing_canonical.clone(),
                            attempted_owner: p.code.clone(),
                            registry: "programmes",
                        });
                    }
                }
                canonical_map.insert(trimmed_alias, canonical.clone());
            }
        }

        Ok(Self {
            programmes,
            canonical_map,
        })
    }

    /// Loads programmes from a JSON file.
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let p = path.as_ref();
        if !p.exists() {
            return Err(eyre!("Programmes configuration file '{}' not found.", p.display()));
        }
        let content = std::fs::read_to_string(p)
            .map_err(|e| eyre!("Failed to read programmes file '{}': {}", p.display(), e))?;
        Self::from_json_str(&content)
            .map_err(|e| eyre!("Error in programmes configuration '{}': {}", p.display(), e))
    }

    /// Parses programmes from a JSON string with full validation.
    pub fn from_json_str(json: &str) -> Result<Self> {
        let progs: Vec<ProgrammeConfig> = serde_json::from_str(json)
            .map_err(|e| eyre!("Failed to parse programmes JSON: {}", e))?;
        Self::from_programmes(progs)
            .map_err(|e| eyre!("Validation error in programmes: {}", e))
    }

    /// Loads programme registry and propagates errors explicitly.
    pub fn load_result() -> Result<Self> {
        if let Ok(env_path) = std::env::var("CBIT_PROGRAMMES_FILE") {
            return Self::from_file(&env_path);
        }
        for candidate in &[
            "config/programmes.json",
            "backend/config/programmes.json",
            "../config/programmes.json",
            "../../config/programmes.json",
        ] {
            let p = Path::new(candidate);
            if p.exists() {
                return Self::from_file(p);
            }
        }
        if std::env::var("CBIT_REQUIRE_CONFIG_FILE").is_ok() {
            return Err(eyre!(
                "Required programme configuration file 'config/programmes.json' not found."
            ));
        }
        Ok(Self::default_cbit())
    }

    /// Auto-loads programme registry, panicking if configuration is explicitly broken.
    pub fn load() -> Self {
        Self::load_result().unwrap_or_else(|e| {
            panic!("Failed to initialize programme registry: {}", e);
        })
    }

    /// Checks whether a given branch code or alias is valid and recognized.
    pub fn is_valid_branch(&self, branch: &str) -> bool {
        let upper = branch.trim().to_uppercase();
        self.canonical_map.contains_key(&upper)
    }

    /// Canonicalizes a branch code or recognized alias into its canonical form.
    pub fn canonicalize(&self, branch: &str) -> Option<String> {
        let upper = branch.trim().to_uppercase();
        if let Some(found) = self.canonical_map.get(&upper) {
            return Some(found.clone());
        }

        // Normalize spacing around punctuation/parentheses for spacing variants like
        // "CSE ( IoT , CSBCT )" without broadening matching to unrelated CSE branches.
        let compact: String = upper
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if let Some(found) = self.canonical_map.get(&compact) {
            return Some(found.clone());
        }
        if matches!(
            compact.as_str(),
            "CSE(IOT,CSBCT)"
                | "CSE(IOT&CSBCT)"
                | "CSE(IOT/CSBCT)"
                | "CSE(IOTANDCSBCT)"
                | "CSE(CSBCT,IOT)"
                | "CSE(CSBCT&IOT)"
                | "CSE-IOT-CSBCT"
                | "CSE(CSBCT)"
        ) {
            return self.canonical_map.get("CET").cloned().or_else(|| Some("CET".to_string()));
        }
        None
    }

    /// Retrieves the official display name for a canonical branch code.
    pub fn get_display_name(&self, code: &str) -> Option<&str> {
        let upper = code.trim().to_uppercase();
        self.programmes
            .iter()
            .find(|p| p.code.trim().to_uppercase() == upper)
            .map(|p| p.name.as_str())
    }

    /// Returns a list of all canonical branch codes.
    pub fn canonical_codes(&self) -> Vec<String> {
        self.programmes.iter().map(|p| p.code.clone()).collect()
    }

    /// Returns all search alias tokens (lowercased) for matching database records against a branch filter.
    pub fn get_search_aliases(&self, branch: &str) -> Vec<String> {
        let trimmed = branch.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }

        let canonical = self.canonicalize(trimmed).unwrap_or_else(|| trimmed.to_uppercase());
        let mut aliases = Vec::new();

        // Always include lowercase canonical code
        aliases.push(canonical.to_lowercase());

        if let Some(prog) = self.programmes.iter().find(|p| p.code.eq_ignore_ascii_case(&canonical)) {
            // Include lowercase programme name
            let name_lower = prog.name.trim().to_lowercase();
            if !name_lower.is_empty() && !aliases.contains(&name_lower) {
                aliases.push(name_lower.clone());
            }
            if name_lower.contains('&') {
                let with_and = name_lower.replace('&', "and");
                if !aliases.contains(&with_and) {
                    aliases.push(with_and);
                }
            } else if name_lower.contains(" and ") {
                let with_amp = name_lower.replace(" and ", " & ");
                if !aliases.contains(&with_amp) {
                    aliases.push(with_amp);
                }
            }

            // Include all configured aliases in lowercase
            for a in &prog.aliases {
                let a_lower = a.trim().to_lowercase();
                if !a_lower.is_empty() && !aliases.contains(&a_lower) {
                    aliases.push(a_lower.clone());
                }
                if a_lower.contains('&') {
                    let with_and = a_lower.replace('&', "and");
                    if !aliases.contains(&with_and) {
                        aliases.push(with_and);
                    }
                    let without_space = a_lower.replace(' ', "");
                    if !aliases.contains(&without_space) {
                        aliases.push(without_space);
                    }
                }
            }
        } else {
            let lower = trimmed.to_lowercase();
            if !aliases.contains(&lower) {
                aliases.push(lower);
            }
        }

        aliases
    }

    /// Dynamically registers a new programme in this registry without code recompilation.
    pub fn add_programme(&mut self, prog: ProgrammeConfig) -> Result<(), RegistryValidationError> {
        let canonical = prog.code.trim().to_uppercase();
        if self
            .programmes
            .iter()
            .any(|p| p.code.trim().to_uppercase() == canonical)
        {
            return Err(RegistryValidationError::DuplicateCanonicalCode {
                code: prog.code.clone(),
                registry: "programmes",
            });
        }
        for alias in &prog.aliases {
            let trimmed = alias.trim().to_uppercase();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(existing) = self.canonical_map.get(&trimmed) {
                if existing != &canonical {
                    return Err(RegistryValidationError::AliasCollision {
                        alias: alias.clone(),
                        existing_owner: existing.clone(),
                        attempted_owner: prog.code.clone(),
                        registry: "programmes",
                    });
                }
            }
        }
        self.canonical_map
            .insert(canonical.clone(), canonical.clone());
        for alias in &prog.aliases {
            let trimmed = alias.trim().to_uppercase();
            if !trimmed.is_empty() {
                self.canonical_map.insert(trimmed, canonical.clone());
            }
        }
        self.programmes.push(prog);
        Ok(())
    }
}

/// In-memory registry of validated academic regulations.
#[derive(Debug, Clone)]
pub struct RegulationRegistry {
    regulations: Vec<RegulationConfig>,
    /// Lookup table mapping uppercase(code | alias) -> canonical uppercase code
    canonical_map: HashMap<String, String>,
}

impl RegulationRegistry {
    /// Creates a registry initialized with default verified CBIT regulations.
    pub fn default_cbit() -> Self {
        let default_regs = vec![
            RegulationConfig {
                code: "R22".into(),
                name: "CBIT Autonomous Academic Regulation 2022".into(),
                effective_year: Some(2022),
                aliases: vec!["2022".into(), "REG-22".into()],
            },
            RegulationConfig {
                code: "R22A".into(),
                name: "CBIT Autonomous Academic Regulation 2022-A".into(),
                effective_year: Some(2022),
                aliases: vec!["REG-22A".into()],
            },
            RegulationConfig {
                code: "R20".into(),
                name: "CBIT Autonomous Academic Regulation 2020".into(),
                effective_year: Some(2020),
                aliases: vec!["2020".into(), "REG-20".into()],
            },
            RegulationConfig {
                code: "R18".into(),
                name: "CBIT Autonomous Academic Regulation 2018".into(),
                effective_year: Some(2018),
                aliases: vec!["2018".into(), "REG-18".into()],
            },
            RegulationConfig {
                code: "R16".into(),
                name: "CBIT Autonomous Academic Regulation 2016".into(),
                effective_year: Some(2016),
                aliases: vec!["2016".into(), "REG-16".into()],
            },
            RegulationConfig {
                code: "R13".into(),
                name: "CBIT Autonomous Academic Regulation 2013".into(),
                effective_year: Some(2013),
                aliases: vec!["2013".into(), "REG-13".into()],
            },
        ];
        Self::from_regulations(default_regs)
            .expect("Default CBIT regulations catalogue must be valid")
    }

    /// Builds a registry from a list of regulation configurations with strict validation.
    ///
    /// Validates:
    /// - Registry is not empty
    /// - All canonical codes are strictly unique
    /// - No alias collides with an existing canonical code of another regulation
    /// - No alias is claimed by multiple regulations
    pub fn from_regulations(
        regulations: Vec<RegulationConfig>,
    ) -> Result<Self, RegistryValidationError> {
        if regulations.is_empty() {
            return Err(RegistryValidationError::EmptyRegistry("regulations"));
        }

        let mut canonical_map = HashMap::new();
        let mut canonical_owners = HashMap::new();

        // Pass 1: register all canonical codes and ensure uniqueness
        for r in &regulations {
            let canonical = r.code.trim().to_uppercase();
            if canonical_owners.contains_key(&canonical) {
                return Err(RegistryValidationError::DuplicateCanonicalCode {
                    code: r.code.clone(),
                    registry: "regulations",
                });
            }
            canonical_owners.insert(canonical.clone(), r.code.clone());
            canonical_map.insert(canonical.clone(), canonical.clone());
        }

        // Pass 2: register aliases, ensuring no collision with canonical codes or other aliases
        for r in &regulations {
            let canonical = r.code.trim().to_uppercase();
            for alias in &r.aliases {
                let trimmed_alias = alias.trim().to_uppercase();
                if trimmed_alias.is_empty() {
                    continue;
                }
                if let Some(owner) = canonical_owners.get(&trimmed_alias) {
                    if owner.trim().to_uppercase() != canonical {
                        return Err(RegistryValidationError::AliasCollidesWithCanonical {
                            alias: alias.clone(),
                            canonical_owner: owner.clone(),
                            registry: "regulations",
                        });
                    }
                }
                if let Some(existing_canonical) = canonical_map.get(&trimmed_alias) {
                    if existing_canonical != &canonical {
                        return Err(RegistryValidationError::AliasCollision {
                            alias: alias.clone(),
                            existing_owner: existing_canonical.clone(),
                            attempted_owner: r.code.clone(),
                            registry: "regulations",
                        });
                    }
                }
                canonical_map.insert(trimmed_alias, canonical.clone());
            }
        }

        Ok(Self {
            regulations,
            canonical_map,
        })
    }

    /// Loads regulations from a JSON file.
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let p = path.as_ref();
        if !p.exists() {
            return Err(eyre!("Regulations configuration file '{}' not found.", p.display()));
        }
        let content = std::fs::read_to_string(p)
            .map_err(|e| eyre!("Failed to read regulations file '{}': {}", p.display(), e))?;
        Self::from_json_str(&content)
            .map_err(|e| eyre!("Error in regulations configuration '{}': {}", p.display(), e))
    }

    /// Parses regulations from a JSON string with full validation.
    pub fn from_json_str(json: &str) -> Result<Self> {
        let regs: Vec<RegulationConfig> = serde_json::from_str(json)
            .map_err(|e| eyre!("Failed to parse regulations JSON: {}", e))?;
        Self::from_regulations(regs)
            .map_err(|e| eyre!("Validation error in regulations: {}", e))
    }

    /// Loads regulation registry and propagates errors explicitly.
    pub fn load_result() -> Result<Self> {
        if let Ok(env_path) = std::env::var("CBIT_REGULATIONS_FILE") {
            return Self::from_file(&env_path);
        }
        for candidate in &[
            "config/regulations.json",
            "backend/config/regulations.json",
            "../config/regulations.json",
            "../../config/regulations.json",
        ] {
            let p = Path::new(candidate);
            if p.exists() {
                return Self::from_file(p);
            }
        }
        if std::env::var("CBIT_REQUIRE_CONFIG_FILE").is_ok() {
            return Err(eyre!(
                "Required regulation configuration file 'config/regulations.json' not found."
            ));
        }
        Ok(Self::default_cbit())
    }

    /// Auto-loads regulation registry, panicking if configuration is explicitly broken.
    pub fn load() -> Self {
        Self::load_result().unwrap_or_else(|e| {
            panic!("Failed to initialize regulation registry: {}", e);
        })
    }

    /// Checks whether a given regulation code or alias is configured in this registry.
    pub fn is_valid_regulation(&self, regulation: &str) -> bool {
        let upper = regulation.trim().to_uppercase();
        self.canonical_map.contains_key(&upper)
    }

    /// Canonicalizes a regulation code or recognized alias into its canonical form,
    /// preserving distinct regulations (e.g. R22A remains R22A, R22 remains R22).
    pub fn canonicalize(&self, regulation: &str) -> Option<String> {
        let upper = regulation.trim().to_uppercase();
        if upper.is_empty() {
            return None;
        }
        if let Some(mapped) = self.canonical_map.get(&upper) {
            Some(mapped.clone())
        } else if let Some(rest) = upper.strip_prefix("R ") {
            Some(format!("R{}", rest.trim()))
        } else if let Some(rest) = upper.strip_prefix("R-") {
            Some(format!("R{}", rest.trim()))
        } else {
            Some(upper)
        }
    }

    /// Retrieves the official title for a canonical regulation code.
    pub fn get_display_name(&self, code: &str) -> Option<&str> {
        let upper = code.trim().to_uppercase();
        self.regulations
            .iter()
            .find(|r| r.code.trim().to_uppercase() == upper)
            .map(|r| r.name.as_str())
    }

    /// Returns a list of all canonical regulation codes.
    pub fn canonical_codes(&self) -> Vec<String> {
        self.regulations.iter().map(|r| r.code.clone()).collect()
    }

    /// Dynamically registers a new regulation in this registry without code recompilation.
    pub fn add_regulation(&mut self, reg: RegulationConfig) -> Result<(), RegistryValidationError> {
        let canonical = reg.code.trim().to_uppercase();
        if self
            .regulations
            .iter()
            .any(|r| r.code.trim().to_uppercase() == canonical)
        {
            return Err(RegistryValidationError::DuplicateCanonicalCode {
                code: reg.code.clone(),
                registry: "regulations",
            });
        }
        for alias in &reg.aliases {
            let trimmed = alias.trim().to_uppercase();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(existing) = self.canonical_map.get(&trimmed) {
                if existing != &canonical {
                    return Err(RegistryValidationError::AliasCollision {
                        alias: alias.clone(),
                        existing_owner: existing.clone(),
                        attempted_owner: reg.code.clone(),
                        registry: "regulations",
                    });
                }
            }
        }
        self.canonical_map
            .insert(canonical.clone(), canonical.clone());
        for alias in &reg.aliases {
            let trimmed = alias.trim().to_uppercase();
            if !trimmed.is_empty() {
                self.canonical_map.insert(trimmed, canonical.clone());
            }
        }
        self.regulations.push(reg);
        Ok(())
    }
}

// Global thread-safe instances
static GLOBAL_BRANCH_REGISTRY: OnceLock<RwLock<BranchRegistry>> = OnceLock::new();
static GLOBAL_REGULATION_REGISTRY: OnceLock<RwLock<RegulationRegistry>> = OnceLock::new();

/// Returns access to the global thread-safe branch registry.
pub fn get_branch_registry() -> &'static RwLock<BranchRegistry> {
    GLOBAL_BRANCH_REGISTRY.get_or_init(|| RwLock::new(BranchRegistry::load()))
}

/// Sets the global branch registry (e.g. from CLI custom config).
pub fn set_branch_registry(registry: BranchRegistry) {
    let global = get_branch_registry();
    if let Ok(mut lock) = global.write() {
        *lock = registry;
    }
}

/// Returns access to the global thread-safe regulation registry.
pub fn get_regulation_registry() -> &'static RwLock<RegulationRegistry> {
    GLOBAL_REGULATION_REGISTRY.get_or_init(|| RwLock::new(RegulationRegistry::load()))
}

/// Sets the global regulation registry (e.g. from CLI custom config).
pub fn set_regulation_registry(registry: RegulationRegistry) {
    let global = get_regulation_registry();
    if let Ok(mut lock) = global.write() {
        *lock = registry;
    }
}

/// Initializes and validates both programme and regulation registries at server/CLI startup.
pub fn init_registries() -> Result<()> {
    BranchRegistry::load_result()
        .map_err(|e| eyre!("Branch registry initialization failed: {}", e))?;
    RegulationRegistry::load_result()
        .map_err(|e| eyre!("Regulation registry initialization failed: {}", e))?;
    let _ = get_branch_registry();
    let _ = get_regulation_registry();
    Ok(())
}

/// Validates whether a branch code or recognized alias is valid against the configured branch registry.
pub fn is_valid_branch(branch: &str) -> bool {
    let reg = get_branch_registry();
    if let Ok(guard) = reg.read() {
        guard.is_valid_branch(branch)
    } else {
        BranchRegistry::default_cbit().is_valid_branch(branch)
    }
}

/// Canonicalizes a branch code or recognized alias into its canonical form.
pub fn canonicalize_branch(branch: &str) -> String {
    let reg = get_branch_registry();
    let opt = if let Ok(guard) = reg.read() {
        guard.canonicalize(branch)
    } else {
        BranchRegistry::default_cbit().canonicalize(branch)
    };
    opt.unwrap_or_else(|| branch.trim().to_uppercase())
}

/// Returns all search alias tokens (lowercased) for matching database records against a branch filter.
pub fn get_search_aliases(branch: &str) -> Vec<String> {
    let reg = get_branch_registry();
    if let Ok(guard) = reg.read() {
        guard.get_search_aliases(branch)
    } else {
        BranchRegistry::default_cbit().get_search_aliases(branch)
    }
}

/// Checks whether a regulation code is configured in the academic curriculum catalogue registry.
pub fn is_configured_regulation(reg: &str) -> bool {
    let registry = get_regulation_registry();
    if let Ok(guard) = registry.read() {
        guard.is_valid_regulation(reg)
    } else {
        RegulationRegistry::default_cbit().is_valid_regulation(reg)
    }
}

/// Validates whether a regulation code is a valid non-empty identifier.
/// Question paper regulations are open and not restricted to a closed whitelist.
pub fn is_valid_regulation(reg: &str) -> bool {
    crate::qp::is_valid_regulation(reg)
}

/// Canonicalizes a regulation code or recognized alias into its canonical form.
pub fn canonicalize_regulation(reg: &str) -> String {
    let registry = get_regulation_registry();
    let opt = if let Ok(guard) = registry.read() {
        guard.canonicalize(reg)
    } else {
        RegulationRegistry::default_cbit().canonicalize(reg)
    };
    opt.unwrap_or_else(|| reg.trim().to_uppercase())
}
