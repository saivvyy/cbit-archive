# CBIT Official Curriculum Catalogue Ingestion & Backfill Guide

This guide documents the ingestion pipeline, dynamic configuration mechanism, and paper backfill tools for the Chaitanya Bharathi Institute of Technology (CBIT) Question Paper Repository.

---

## 1. Academic Eligibility & Classification Model

The system enforces a clean, orthogonal separation between academic course classification and branch eligibility.

### Rules of Representation

1. **Institution-Wide Subject** (`is_institution_wide = true`)
   - Explicitly available across all eligible institutional branches.
   - Must be explicitly marked `is_institution_wide = true`.
   - Must have an empty `eligible_branches` list (specifying branches while marked institution-wide is rejected as contradictory).
   - Accepted across any configured branch during upload, edit, or backfill.

2. **Open Elective** (`is_open_elective = true`)
   - Describes the **academic course classification** of the subject (elective offered outside the core department).
   - **Does NOT automatically imply universal availability to every branch.**
   - Eligibility must be explicitly represented:
     - **Universal Open Elective**: If open to all institutional branches, represent this explicitly by setting **both** `is_open_elective = true` and `is_institution_wide = true` with empty `eligible_branches`.
     - **Restricted Open Elective**: If available only to specific departments, set `is_open_elective = true`, `is_institution_wide = false`, and explicitly list the allowed branches in `eligible_branches` (e.g. `["CSE", "IT"]`).
   - Any submission from an ineligible branch is rejected with an `IneligibleBranch` error.

3. **Department-Specific Subject** (`is_open_elective = false`, `is_institution_wide = false`)
   - Must have an explicit, non-empty branch mapping in `eligible_branches`.
   - Submissions from unlisted branches are strictly rejected.
   - An empty branch list is **never** assumed institution-wide.

---

## 2. Dynamic Programme Catalogue (`config/programmes.json`)

Academic programmes (departments and specializations) are maintained in a configurable catalogue, decoupling canonical identifiers from display names and aliases.

### Configuration Format
File: `config/programmes.json`
```json
[
  {
    "code": "CSE",
    "name": "Computer Science and Engineering",
    "aliases": []
  },
  {
    "code": "AI&DS",
    "name": "Artificial Intelligence and Data Science",
    "aliases": ["AIDS"]
  },
  {
    "code": "CSE-AIML",
    "name": "Computer Science and Engineering (Artificial Intelligence and Machine Learning)",
    "aliases": ["AIML"]
  },
  {
    "code": "CSE-IOT",
    "name": "Computer Science and Engineering (IoT & Cyber Security including Blockchain Technology)",
    "aliases": ["IOT"]
  }
]
```

### Adding a New Verified Programme Without Code Changes
To add a newly approved CBIT degree programme or specialization:
1. Open `config/programmes.json` (or supply a custom file via `--programmes-file <PATH>` or `CBIT_PROGRAMMES_FILE` environment variable).
2. Append the new programme entry:
   ```json
   {
     "code": "MTECH-ES",
     "name": "M.Tech in Embedded Systems and VLSI Design",
     "aliases": ["ES", "MTECH-VLSI"]
   }
   ```
3. The server and ingestion tools will immediately recognize `MTECH-ES` and canonicalize any input using `ES` or `MTECH-VLSI` to `MTECH-ES`.
4. **No Rust source code changes or recompilation are required.**

---

## 3. Dynamic Regulation Catalogue (`config/regulations.json`)

Regulations are validated against a curated catalogue rather than arbitrary naming regexes.

### Configuration Format
File: `config/regulations.json`
```json
[
  {
    "code": "R22",
    "name": "CBIT Autonomous Academic Regulation 2022",
    "effective_year": 2022,
    "aliases": ["2022", "REG-22"]
  },
  {
    "code": "R20",
    "name": "CBIT Autonomous Academic Regulation 2020",
    "effective_year": 2020,
    "aliases": ["2020", "REG-20"]
  },
  {
    "code": "R18",
    "name": "CBIT Autonomous Academic Regulation 2018",
    "effective_year": 2018,
    "aliases": ["2018", "REG-18"]
  },
  {
    "code": "R16",
    "name": "CBIT Autonomous Academic Regulation 2016",
    "effective_year": 2016,
    "aliases": ["2016", "REG-16"]
  },
  {
    "code": "R13",
    "name": "CBIT Autonomous Academic Regulation 2013",
    "effective_year": 2013,
    "aliases": ["2013", "REG-13"]
  }
]
```

### Adding a New Regulation Without Code Changes
When CBIT issues a new regulation (e.g. `R24` or `R25`):
1. Open `config/regulations.json` (or supply a custom file via `--regulations-file <PATH>` or `CBIT_REGULATIONS_FILE`).
2. Add the regulation configuration:
   ```json
   {
     "code": "R24",
     "name": "CBIT Autonomous Academic Regulation 2024",
     "effective_year": 2024,
     "aliases": ["2024", "REG-24"]
   }
   ```
3. Unknown regulations (e.g. `R99` or typos) are strictly rejected with a clear error listing the valid regulations.

---

## 4. Ingestion CLI Tool: `import-catalogue`

### Command Syntax
```powershell
cargo run --bin import-catalogue -- --file <PATH_TO_FILE> [OPTIONS]
```

### Available Options
- `-f, --file <PATH>`: Absolute or relative path to the `.csv` or `.json` curriculum catalogue file (**required**).
- `--dry-run`: Performs complete parsing, validation, and database conflict checking within an atomic transaction that is rolled back. No database changes are committed.
- `--update`: Allows modifying existing catalogue entries (updates course name, semester, elective flags, and synchronizes branch mappings). Without this flag, existing records are skipped without alteration.
- `--programmes-file <PATH>`: Optional path to a custom programmes configuration JSON file.
- `--regulations-file <PATH>`: Optional path to a custom regulations configuration JSON file.
- `-y, --yes`: Non-interactive mode. Skips user confirmation prompts (useful for automated CI/CD ingestion).

### Usage Examples
```powershell
# Preview changes from a CSV curriculum file (dry-run):
cargo run --bin import-catalogue -- --file examples/synthetic_curriculum_example.csv --dry-run

# Ingest and update subjects with live database commit:
cargo run --bin import-catalogue -- --file curriculum_r22.csv --update --yes
```

---

## 5. Backfill CLI Tool: `backfill-subjects`

The backfill utility links unclassified or unlinked question papers (`iqps.subject_id IS NULL`) to official catalogue entries.

### Backfill Decision Matrix

| Paper Metadata vs. Catalogue Definition | Action | Persisted `subject_id` | Log Classification |
| :--- | :--- | :--- | :--- |
| Exact match on `(course_code, regulation, semester, branch)` | Link paper | Assigned matching `subjects.id` | `[+] LINKED` |
| Paper already has linked `subject_id` (when `--include-all` is used) | Preserve | Unmodified | `[=] ALREADY LINKED` |
| Unclassified regulation with multiple candidate subjects | Isolate | Remains `NULL` | `[?] AMBIGUOUS` |
| `course_code + regulation` uncatalogued | Skip | Remains `NULL` | `[-] SKIPPED (Uncatalogued)` |
| Semester contradicts catalogue semester | Isolate | Remains `NULL` | `[!] CONFLICT (Semester Mismatch)` |
| Branch not in `subject_branches` (and not institution-wide) | Isolate | Remains `NULL` | `[!] CONFLICT (Branch Ineligible)` |

### Command Syntax
```powershell
cargo run --bin backfill-subjects -- [OPTIONS]
```

### Available Options
- `--dry-run`: Runs matching and conflict analysis without writing changes to the database.
- `-r, --regulation <REG>`: Restricts backfill to papers under a specific regulation (e.g. `R22`).
- `--include-all`: Scans all non-deleted papers, reporting already-linked records while preserving their foreign keys.
- `--programmes-file <PATH>`: Optional path to a custom programmes configuration JSON file.
- `--regulations-file <PATH>`: Optional path to a custom regulations configuration JSON file.
- `-y, --yes`: Skips confirmation prompt.
