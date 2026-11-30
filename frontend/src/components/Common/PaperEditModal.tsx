import { useEffect, useState, useMemo, useRef } from "react";
import toast from "react-hot-toast";
import Fuse from "fuse.js";
import { useTheme } from "../../utils/theme";

import {
  validate,
  validateCourseCode,
  validateExam,
  validateSemester,
  validateYear,
} from "../../utils/validateInput";
import {
  Exam,
  IAdminDashboardQP,
  IErrorMessage,
  IQuestionPaperFile,
  Semester,
} from "../../types/question_paper";
import { IExtractedDetails, type ExtractionProvenance } from "../../utils/autofillData";
import "./styles/paper_edit_modal.scss";
import {
  FaArrowLeft,
  FaArrowRight,
  FaBan,
  FaFilePdf,
  FaRegTrashCan,
  FaCalendar,
  FaArrowRotateRight,
  FaCheck,
  FaLayerGroup,
  FaSliders,
  FaEye,
  FaBookOpen,
  FaGraduationCap,
  FaFileLines,
} from "react-icons/fa6";
import { IoClose } from "react-icons/io5";
import Spinner from "../Spinner/Spinner";
import { FormGroup, RadioGroup, NumberInput, SuggestionTextInput, ISuggestion } from "./Form";

import COURSE_CODE_MAP from "../../data/courses.json";
import { makeRequest } from "../../utils/backend";
import { normalizeCanonicalExam } from "../../utils/autofillData";
import { IEndpointTypes } from "../../types/backend";
import { useAuthContext } from "../../utils/auth";
import { QPCard } from "../AdminDashboard/QPCard";
import PdfViewer from "./PdfViewer";
import { formatCourseTitle } from "../../utils/formatCourseTitle";

type UpdateQPHandler<T> = (qp: T, replace: number[]) => Promise<boolean | void> | boolean | void;

interface IPaperEditModalProps<T> {
  onClose: () => void;
  selectPrev?: (() => void) | null;
  selectNext?: (() => void) | null;
  qPaper: T;
  updateQPaper: UpdateQPHandler<T>;
  ocrDetails?: IExtractedDetails;
  provenance?: ExtractionProvenance;
  onDelete?: React.MouseEventHandler<HTMLButtonElement>;
  editPaper?: (id: number) => void;
}

type ActiveTab = "editor" | "preview" | "similar";

function PaperEditModal<T extends IQuestionPaperFile | IAdminDashboardQP>(
  props: IPaperEditModalProps<T>
) {
  const auth = useAuthContext();
  const { theme } = useTheme();

  const sanitizePaper = (qp: T): T => {
    if (qp && qp.exam) {
      const norm = normalizeCanonicalExam(qp.exam);
      if (norm !== qp.exam) {
        return { ...qp, exam: norm };
      }
    }
    return qp;
  };

  const [data, setData] = useState<T>(() => sanitizePaper(props.qPaper));
  const [validationErrors, setValidationErrors] = useState<IErrorMessage>(() => validate(sanitizePaper(props.qPaper)));
  const [isDataValid, setIsDataValid] = useState<boolean>(false);
  const [isSubmitting, setIsSubmitting] = useState<boolean>(false);

  const [similarPapers, setSimilarPapers] = useState<IAdminDashboardQP[]>([]);
  const [awaitingSimilarPapers, setAwaitingSimilarPapers] = useState<boolean>(false);
  const [replacingPapers, setReplacingPapers] = useState<IAdminDashboardQP[]>([]);

  const [courseCodeSuggestions, setCourseCodeSuggestions] = useState<ISuggestion<null>[]>([]);
  const [courseNameSuggestions, setCourseNameSuggestions] = useState<
    ISuggestion<[course_code: string, course_name: string]>[]
  >([]);

  const [courseCodeSuggTimeout, setCourseCodeSuggTimeout] = useState<number | null>(null);
  const [courseNameSuggTimeout, setCourseNameSuggTimeout] = useState<number | null>(null);
  const [validityTimeout, setValidityTimeout] = useState<number | null>(null);

  // Responsive tab switcher for smaller screens or tab toggling
  const [activeTab, setActiveTab] = useState<ActiveTab>("editor");
  const [similarExpanded, setSimilarExpanded] = useState<boolean>(false);

  const editorPaneRef = useRef<HTMLDivElement>(null);

  // Lock body scroll while workspace modal is open to prevent outer page scroll & wheel leakage
  useEffect(() => {
    const originalOverflow = document.body.style.overflow;
    const originalOverscroll = document.body.style.overscrollBehavior;
    document.body.style.overflow = "hidden";
    document.body.style.overscrollBehavior = "contain";

    return () => {
      document.body.style.overflow = originalOverflow;
      document.body.style.overscrollBehavior = originalOverscroll;
    };
  }, []);

  const changeData = <K extends keyof T>(property: K, value: T[K]) => {
    setData((prev_data) => ({
      ...prev_data,
      [property]: value,
    }));
  };

  const debounce = (prevTimeout: number | null, handler: Function, interval = 600) => {
    if (prevTimeout !== null) clearTimeout(prevTimeout);
    return setTimeout(handler, interval);
  };

  // Check for data validity on change
  useEffect(() => {
    setValidityTimeout(
      debounce(
        validityTimeout,
        () => {
          const errors = validate(data);
          setValidationErrors(errors);
          setIsDataValid(Object.values(errors).every((err) => err === null));
        },
        300
      )
    );
  }, [data]);

  useEffect(() => {
    setData(sanitizePaper(props.qPaper));
    if (editorPaneRef.current) {
      editorPaneRef.current.scrollTop = 0;
    }
  }, [props.qPaper]);

  // Automatically fill the course name if course code matches
  useEffect(() => {
    if (data.course_code.length === 7) {
      if (data.course_code in COURSE_CODE_MAP) {
        changeData(
          "course_name",
          COURSE_CODE_MAP[data.course_code as keyof typeof COURSE_CODE_MAP]
        );
        setCourseCodeSuggestions([]);
      }
    }
  }, [data.course_code]);

  const getSimilarPapers = async (
    details: IEndpointTypes["similar"]["request"],
    currentPaperId: number
  ) => {
    setAwaitingSimilarPapers(true);
    const response = await makeRequest("similar", "get", details, auth.jwt);

    if (response.status === "success") {
      setSimilarPapers(response.data.filter((paper) => paper.id !== currentPaperId));
    } else {
      toast.error(
        `Error getting similar papers: ${response.message} (${response.status_code})`
      );
    }

    setAwaitingSimilarPapers(false);
  };

  if ("filelink" in props.qPaper) {
    useEffect(() => {
      if (validateCourseCode(data.course_code)) {
        const similarityDetails: IEndpointTypes["similar"]["request"] = {
          course_code: data.course_code,
        };

        if ("id" in data && typeof data.id === "number" && data.id > 0) {
          similarityDetails["id"] = data.id;
        }
        if (data.regulation) similarityDetails["regulation"] = data.regulation;
        if (data.branch) similarityDetails["branch"] = data.branch;
        if (validateYear(data.year)) similarityDetails["year"] = data.year;
        if (validateExam(data.exam) && data.exam !== "") similarityDetails["exam"] = data.exam;
        if (validateSemester(data.semester)) similarityDetails["semester"] = data.semester;
        if (data.session) similarityDetails["session"] = data.session;
        if (data.exam_set) similarityDetails["exam_set"] = data.exam_set;
        if (data.variant) similarityDetails["variant"] = data.variant;

        getSimilarPapers(similarityDetails, "id" in data ? (data as any).id : -1);
      }
    }, [
      data.course_code,
      data.regulation,
      data.branch,
      data.year,
      data.exam,
      data.semester,
      data.session,
      data.exam_set,
      data.variant,
      "id" in data ? (data as any).id : -1,
    ]);
  }

  const courseCodeNameMap = useMemo(() => Object.entries(COURSE_CODE_MAP), []);

  const courseNamesFuse = useMemo(
    () =>
      new Fuse(courseCodeNameMap, {
        isCaseSensitive: false,
        minMatchCharLength: 3,
        ignoreLocation: true,
        keys: ["1"],
      }),
    [courseCodeNameMap]
  );

  useEffect(() => {
    setCourseCodeSuggTimeout(
      debounce(courseCodeSuggTimeout, () =>
        setCourseCodeSuggestions(
          trimSuggestions(
            courseCodeNameMap.filter(([code]) => code.startsWith(data.course_code))
          ).map(([code]) => ({ displayValue: code, context: null }))
        )
      )
    );
  }, [data.course_code]);

  useEffect(() => {
    if (data.course_name.length > 3) {
      setCourseNameSuggTimeout(
        debounce(courseNameSuggTimeout, () =>
          setCourseNameSuggestions(
            trimSuggestions(
              courseNamesFuse.search(data.course_name).map((result) => result.item)
            ).map(([course_code, course_name]: [string, string]) => ({
              displayValue: `${course_name} (${course_code})`,
              context: [course_code, course_name],
            }))
          )
        )
      );
    } else {
      setCourseNameSuggestions([]);
      if (courseNameSuggTimeout) {
        clearTimeout(courseNameSuggTimeout);
        setCourseCodeSuggTimeout(null);
      }
    }
  }, [data.course_name]);

  const trimSuggestions = (results: any[]) => {
    if (results.length < 2) return [];
    return results.slice(0, 5);
  };

  // Filename resolution for header badge
  const displayFilename = useMemo(() => {
    if ("file" in data && data.file) return data.file.name;
    if ("filelink" in data && data.filelink) {
      try {
        return new URL(data.filelink).pathname.split("/").slice(-1)[0];
      } catch {
        return data.filelink.split("/").slice(-1)[0];
      }
    }
    return "Question Paper PDF";
  }, [data]);

  // Determine PDF source
  const pdfUrl = "filelink" in data ? data.filelink : undefined;
  const pdfFile = "file" in data ? data.file : undefined;

  const handleSaveOrApprove = async (overrideApproveStatus?: boolean) => {
    if (isSubmitting) return;

    const errors = validate(data);
    const valid = Object.values(errors).every((err) => err === null);
    if (!valid) {
      setValidationErrors(errors);
      setIsDataValid(false);
      toast.error("Please complete all required fields before proceeding.");
      return;
    }

    setIsSubmitting(true);
    try {
      const qpToSave: T =
        overrideApproveStatus !== undefined && "approve_status" in data
          ? { ...data, approve_status: overrideApproveStatus }
          : data;

      const isApproval =
        "approve_status" in qpToSave && Boolean(qpToSave.approve_status);

      if (!("approve_status" in qpToSave)) {
        toast.success("File details updated successfully");
      }

      const result = await props.updateQPaper(
        qpToSave,
        replacingPapers.map((x) => x.id)
      );

      // A return of false explicitly indicates failure
      const success = result === undefined ? true : Boolean(result);

      if (success) {
        if (isApproval || !("approve_status" in qpToSave)) {
          props.onClose();
        }
      }
    } catch (err: any) {
      console.error("Submission failed:", err);
      toast.error(`Submission failed: ${err?.message || "Unknown error"}`);
    } finally {
      setIsSubmitting(false);
    }
  };

  return (
    <div className="modal-overlay" role="dialog" aria-modal="true" aria-labelledby="workspace-title">
      <div className="paper-edit-workspace">
        {/* Workspace Unified Header */}
        <header className="workspace-header">
          <div className="header-identity">
            <img
              src={theme === "dark" ? "/branding/logo-symbol-mono-inverted.svg" : "/branding/logo-symbol-mono.svg"}
              alt="CBIT Archive Emblem"
              className="identity-brand-emblem"
              width="28"
              height="28"
            />
            <div className="identity-code-badge">{data.course_code || "NEW"}</div>
            <div className="identity-details">
              <h2 id="workspace-title" className="identity-title">
                {formatCourseTitle(data.course_name) || "Untitled Question Paper"}
              </h2>
              <div className="identity-meta">
                <span className="meta-filename" title={displayFilename}>
                  <FaFilePdf aria-hidden="true" />
                  <span>{displayFilename}</span>
                </span>
                {data.regulation && (
                  <span className="meta-tag regulation-tag">{data.regulation}</span>
                )}
                {Boolean(data.year) && (
                  <span className="meta-tag year-tag">{data.year}</span>
                )}
                {"approve_status" in data && (
                  <span
                    className={`meta-tag status-tag ${data.approve_status ? "approved" : "pending"
                      }`}
                  >
                    {data.approve_status ? "Approved" : "Pending Review"}
                  </span>
                )}
              </div>
            </div>
          </div>

          <div className="header-actions">
            {/* Prev / Next Paper Stepper (Admin Queue Navigation) */}
            {(props.selectPrev !== undefined || props.selectNext !== undefined) && (
              <div className="stepper-group" aria-label="Paper Navigation">
                <button
                  type="button"
                  onClick={(e) => {
                    e.preventDefault();
                    props.selectPrev?.();
                  }}
                  className="stepper-btn"
                  disabled={!props.selectPrev || isSubmitting}
                  title="Previous Paper in Queue"
                  aria-label="Previous Paper"
                >
                  <FaArrowLeft aria-hidden="true" />
                  <span className="stepper-label">Prev</span>
                </button>
                <button
                  type="button"
                  onClick={(e) => {
                    e.preventDefault();
                    props.selectNext?.();
                  }}
                  className="stepper-btn"
                  disabled={!props.selectNext || isSubmitting}
                  title="Next Paper in Queue"
                  aria-label="Next Paper"
                >
                  <span className="stepper-label">Next</span>
                  <FaArrowRight aria-hidden="true" />
                </button>
              </div>
            )}

            <button
              type="button"
              className="workspace-close-btn"
              onClick={(e) => {
                e.preventDefault();
                props.onClose();
              }}
              disabled={isSubmitting}
              title="Close Workspace (Esc)"
              aria-label="Close Workspace"
            >
              <IoClose aria-hidden="true" />
            </button>
          </div>
        </header>

        {/* Responsive Mobile / Tablet Tab Switcher */}
        <div className="workspace-tabs-bar" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "preview"}
            className={`tab-btn ${activeTab === "preview" ? "active" : ""}`}
            onClick={() => setActiveTab("preview")}
          >
            <FaEye aria-hidden="true" />
            <span>PDF Preview</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "editor"}
            className={`tab-btn ${activeTab === "editor" ? "active" : ""}`}
            onClick={() => setActiveTab("editor")}
          >
            <FaSliders aria-hidden="true" />
            <span>Course Details</span>
          </button>
          {"filelink" in data && (
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === "similar"}
              className={`tab-btn ${activeTab === "similar" ? "active" : ""}`}
              onClick={() => setActiveTab("similar")}
            >
              <FaLayerGroup aria-hidden="true" />
              <span>Similar Papers</span>
              {similarPapers.length > 0 && (
                <span className="tab-counter">{similarPapers.length}</span>
              )}
            </button>
          )}
        </div>

        {/* Workspace Dual-Pane Body */}
        <div className={`workspace-body show-${activeTab}`}>
          {/* Left Pane: PDF Viewer (~45% Desktop Width) */}
          <section className="pane-preview" aria-label="PDF Document Preview">
            <PdfViewer
              url={pdfUrl}
              file={pdfFile}
              title={formatCourseTitle(data.course_name)}
            />
          </section>

          {/* Right Pane: Metadata Form & Inline Similar Papers (~55% Desktop Width) */}
          <section ref={editorPaneRef} className="pane-editor" aria-label="Paper Metadata Editor">
            {/* View A: Metadata Form */}
            <div className={`editor-content ${activeTab === "similar" ? "hide-on-mobile" : ""}`}>
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  handleSaveOrApprove();
                }}
              >
                {props.provenance?.conflicts && props.provenance.conflicts.length > 0 && (
                  <div className="validation-warning" role="status" style={{ marginBottom: '0.75rem' }}>
                    Conflicting OCR candidates detected — please verify:{" "}
                    {props.provenance.conflicts
                      .map((c) => `${c.field} (Vision: "${c.visionValue}" vs OCR: "${c.ocrValue}")`)
                      .join("; ")}
                  </div>
                )}
                {/* 1. Paper Identification */}
                <fieldset className="form-section">
                  <legend className="section-title">
                    <FaBookOpen className="section-icon" aria-hidden="true" />
                    <span>Paper Identification</span>
                  </legend>

                  <div className="field-grid two-columns">
                    <FormGroup
                      label="Course Code:"
                      validationError={validationErrors.courseCodeErr}
                    >
                      <SuggestionTextInput
                        value={
                          data.course_code.toLowerCase() === "unknown course" ||
                            data.course_code.toLowerCase() === "unknown"
                            ? ""
                            : data.course_code
                        }
                        placeholder="e.g. 22ITC01N"
                        onValueChange={(value) =>
                          changeData("course_code", value.toUpperCase())
                        }
                        suggestions={courseCodeSuggestions}
                        inputProps={{ required: true, autoFocus: false }}
                      />
                    </FormGroup>

                    <FormGroup
                      label="Exam Year (Calendar):"
                      validationError={validationErrors.yearErr}
                    >
                      <NumberInput
                        id="year"
                        required
                        value={
                          typeof data.year === "string" ? parseInt(data.year) : data.year
                        }
                        setValue={(value) => changeData("year", value)}
                      />
                    </FormGroup>
                  </div>

                  <FormGroup
                    label="Course Name / Title:"
                    validationError={validationErrors.courseNameErr}
                  >
                    <SuggestionTextInput
                      value={
                        data.course_name.toLowerCase() === "unknown course" ||
                          data.course_name.toLowerCase() === "unknown"
                          ? ""
                          : data.course_name
                      }
                      placeholder="Enter canonical course title"
                      onValueChange={(value) =>
                        changeData("course_name", value.toUpperCase())
                      }
                      suggestions={courseNameSuggestions}
                      onSuggestionSelect={({
                        context: [course_code, course_name],
                      }) => {
                        changeData("course_name", course_name);
                        changeData("course_code", course_code);
                      }}
                      inputProps={{ required: true }}
                    />
                  </FormGroup>
                </fieldset>

                {/* 2. Academic Information */}
                <fieldset className="form-section">
                  <legend className="section-title">
                    <FaGraduationCap className="section-icon" aria-hidden="true" />
                    <span>Academic Information</span>
                  </legend>

                  <div className="field-grid two-columns">
                    <FormGroup
                      label="Academic Regulation:"
                      validationError={validationErrors.regulationErr}
                    >
                      <input
                        type="text"
                        id="regulation"
                        placeholder="e.g. R22, R20, R18"
                        required
                        value={data.regulation || ""}
                        onChange={(e) =>
                          changeData("regulation", e.target.value.toUpperCase())
                        }
                      />
                    </FormGroup>

                    <FormGroup
                      label="Academic Year:"
                      validationError={validationErrors.academicYearErr}
                    >
                      <input
                        type="text"
                        id="academic_year"
                        placeholder="e.g. 2023-2024"
                        value={data.academic_year || ""}
                        onChange={(e) => changeData("academic_year", e.target.value)}
                      />
                    </FormGroup>
                  </div>

                  <FormGroup
                    label="Branch / Department Codes:"
                    validationError={validationErrors.branchErr}
                  >
                    <input
                      type="text"
                      id="branch"
                      placeholder="e.g. CSE, IT, AI&DS"
                      value={data.branch || ""}
                      onChange={(e) =>
                        changeData("branch", e.target.value.toUpperCase())
                      }
                    />
                  </FormGroup>

                  <FormGroup
                    label="Semester:"
                    validationError={validationErrors.semesterErr}
                  >
                    <div className="semester-pill-group" role="radiogroup" aria-label="Semester selection">
                      {[1, 2, 3, 4, 5, 6, 7, 8].map((sem) => {
                        const isEven = sem % 2 === 0;
                        const isSelected = data.semester?.toString() === sem.toString();
                        return (
                          <button
                            key={sem}
                            type="button"
                            role="radio"
                            aria-checked={isSelected}
                            className={`sem-pill ${isSelected ? "selected" : ""}`}
                            onClick={(e) => {
                              e.preventDefault();
                              changeData("semester", sem.toString());
                            }}
                          >
                            <span className="sem-num">Sem {sem}</span>
                            <span className="sem-type">{isEven ? "Even" : "Odd"}</span>
                          </button>
                        );
                      })}
                    </div>
                  </FormGroup>
                </fieldset>

                {/* 3. Examination Details */}
                <fieldset className="form-section">
                  <legend className="section-title">
                    <FaFileLines className="section-icon" aria-hidden="true" />
                    <span>Examination Details</span>
                  </legend>

                  <FormGroup label="Exam Category:" validationError={validationErrors.examErr}>
                    <RadioGroup
                      options={[
                        { label: "Mid 1", value: "mid1" },
                        { label: "Mid 2", value: "mid2" },
                        { label: "SEE", value: "see" },
                        { label: "Supplementary", value: "supplementary" },
                      ]}
                      value={data.exam as Exam}
                      onSelect={(value: Exam) => changeData("exam", value)}
                    />
                  </FormGroup>

                  <FormGroup label="Additional Examination Note:" validationError={null}>
                    <div className="additional-note">
                      <div className="note-options">
                        <button
                          type="button"
                          className={`note-option none ${data.note === "" ? "enabled" : ""}`}
                          onClick={(e) => {
                            e.preventDefault();
                            changeData("note", "");
                          }}
                        >
                          <FaBan aria-hidden="true" /> <span>None</span>
                        </button>
                        <button
                          type="button"
                          className={`note-option ${data.note === "Supplementary" ? "enabled" : ""
                            }`}
                          onClick={(e) => {
                            e.preventDefault();
                            changeData("note", "Supplementary");
                          }}
                        >
                          <FaArrowRotateRight aria-hidden="true" /> <span>Supplementary Exam</span>
                        </button>
                        <button
                          type="button"
                          className={`note-option ${data.note.match(/^Slot [A-Z]$/) !== null ? "enabled" : ""
                            }`}
                          onClick={(e) => {
                            e.preventDefault();
                            changeData("note", "Slot A");
                          }}
                        >
                          <FaCalendar aria-hidden="true" /> <span>Multiple Slots</span>
                        </button>
                      </div>

                      <div className="note-customize">
                        {data.note.match(/^Slot [A-Z]$/) && (
                          <div className="slot-picker">
                            <label htmlFor="slot-input">Slot Letter:</label>
                            <NumberInput
                              alphabetical={true}
                              value={data.note.charCodeAt(data.note.length - 1)}
                              setValue={(value) =>
                                changeData("note", `Slot ${String.fromCharCode(value)}`)
                              }
                            />
                          </div>
                        )}
                        {"approve_status" in data && (
                          <div className="custom-note-input">
                            <label htmlFor="custom-note">Custom Note / Session Info:</label>
                            <SuggestionTextInput
                              placeholder="e.g. FN Session, Set A"
                              value={data.note}
                              onValueChange={(value) => changeData("note", value)}
                              suggestions={[]}
                            />
                          </div>
                        )}
                      </div>
                    </div>
                  </FormGroup>

                  {"approve_status" in data && (
                    <FormGroup label="Archive Approval Status:">
                      <div className="approve-status">
                        <button
                          type="button"
                          className={`status-toggle-btn approve-btn ${data.approve_status ? "active" : ""
                            }`}
                          onClick={(e) => {
                            e.preventDefault();
                            changeData("approve_status" as keyof T, true as T[keyof T]);
                          }}
                        >
                          <FaCheck aria-hidden="true" />
                          <span>Approved (Publish to Search)</span>
                        </button>
                        <button
                          type="button"
                          className={`status-toggle-btn unapprove-btn ${!data.approve_status ? "active" : ""
                            }`}
                          onClick={(e) => {
                            e.preventDefault();
                            changeData("approve_status" as keyof T, false as T[keyof T]);
                          }}
                        >
                          <span>Unapproved (Hold in Queue)</span>
                        </button>
                      </div>
                    </FormGroup>
                  )}
                </fieldset>

                {/* 4. Similar Papers Inline Section (Desktop) */}
                {"filelink" in data && (
                  <div className="similar-papers-inline-section">
                    <button
                      type="button"
                      className="similar-accordion-toggle"
                      onClick={() => setSimilarExpanded((prev) => !prev)}
                    >
                      <div className="toggle-title">
                        <FaLayerGroup aria-hidden="true" />
                        <span>Similar Papers in Archive</span>
                        <span className="similar-badge">{similarPapers.length}</span>
                      </div>
                      <span className="toggle-label">
                        {similarExpanded ? "Collapse" : "Review Replacements"}
                      </span>
                    </button>

                    {similarExpanded && (
                      <div className="similar-accordion-body">
                        {awaitingSimilarPapers ? (
                          <div className="similar-loading">
                            <Spinner />
                            <span>Scanning archive for matching papers...</span>
                          </div>
                        ) : similarPapers.length === 0 ? (
                          <p className="no-similar-text">
                            No potential duplicate or matching papers found in the archive.
                          </p>
                        ) : (
                          <>
                            <p className="similar-instruction">
                              Select existing papers to mark them for replacement upon saving this entry.
                            </p>
                            <div className="similar-list">
                              {similarPapers.map((paper, i) => (
                                <QPCard
                                  qPaper={paper}
                                  key={paper.id || i}
                                  onToggle={(selected) => {
                                    if (!selected) {
                                      if (!replacingPapers.some((p) => p.id === paper.id)) {
                                        setReplacingPapers((prev) => [...prev, paper]);
                                      }
                                    } else {
                                      setReplacingPapers((prev) =>
                                        prev.filter((p) => p.id !== paper.id)
                                      );
                                    }
                                  }}
                                  onEdit={
                                    props.editPaper &&
                                    (() => props.editPaper?.(paper.id))
                                  }
                                />
                              ))}
                            </div>
                          </>
                        )}
                      </div>
                    )}
                  </div>
                )}
              </form>
            </div>

            {/* View B: Similar Papers Tab (Mobile View) */}
            {"filelink" in data && activeTab === "similar" && (
              <div className="similar-papers-mobile-tab">
                <h3 className="section-title">
                  <FaLayerGroup className="section-icon" aria-hidden="true" />
                  <span>Similar Papers ({similarPapers.length})</span>
                </h3>
                {awaitingSimilarPapers ? (
                  <div className="similar-loading">
                    <Spinner />
                    <span>Searching archive...</span>
                  </div>
                ) : similarPapers.length === 0 ? (
                  <p className="no-similar-text">
                    No matching papers found in archive.
                  </p>
                ) : (
                  <>
                    <p className="similar-instruction">
                      Select papers to replace upon approval.
                    </p>
                    <div className="similar-list">
                      {similarPapers.map((paper, i) => (
                        <QPCard
                          qPaper={paper}
                          key={paper.id || i}
                          onToggle={(selected) => {
                            if (!selected) {
                              if (!replacingPapers.some((p) => p.id === paper.id)) {
                                setReplacingPapers((prev) => [...prev, paper]);
                              }
                            } else {
                              setReplacingPapers((prev) =>
                                prev.filter((p) => p.id !== paper.id)
                              );
                            }
                          }}
                          onEdit={
                            props.editPaper &&
                            (() => props.editPaper?.(paper.id))
                          }
                        />
                      ))}
                    </div>
                  </>
                )}
              </div>
            )}
          </section>
        </div>

        {/* Workspace Stable Action Footer */}
        <footer className="workspace-footer">
          <div className="footer-left">
            {props.onDelete !== undefined && (
              <button
                type="button"
                onClick={props.onDelete}
                className="btn-delete"
                title="Delete Paper from Queue"
                disabled={isSubmitting}
              >
                <FaRegTrashCan aria-hidden="true" />
                <span>Delete Submission</span>
              </button>
            )}
          </div>

          <div className="footer-right">
            <button
              type="button"
              onClick={(e) => {
                e.preventDefault();
                props.onClose();
              }}
              className="btn-cancel"
              disabled={isSubmitting}
            >
              Cancel
            </button>

            {"approve_status" in data ? (
              <>
                {!data.approve_status && (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.preventDefault();
                      handleSaveOrApprove(false);
                    }}
                    disabled={!isDataValid || isSubmitting}
                    className="btn-update-details"
                  >
                    {isSubmitting ? "Saving..." : "Update Details"}
                  </button>
                )}

                <button
                  type="button"
                  onClick={(e) => {
                    e.preventDefault();
                    handleSaveOrApprove(true);
                  }}
                  disabled={!isDataValid || isSubmitting}
                  className="btn-save btn-approve"
                >
                  {isSubmitting ? (
                    <>
                      <Spinner />
                      <span>Publishing...</span>
                    </>
                  ) : (
                    <>
                      <FaCheck aria-hidden="true" />
                      <span>Approve & Publish to Archive</span>
                    </>
                  )}
                </button>
              </>
            ) : (
              <button
                type="button"
                onClick={(e) => {
                  e.preventDefault();
                  handleSaveOrApprove();
                }}
                disabled={!isDataValid || isSubmitting}
                className="btn-save"
              >
                {isSubmitting ? (
                  <>
                    <Spinner />
                    <span>Saving...</span>
                  </>
                ) : (
                  "Save Paper"
                )}
              </button>
            )}
          </div>
        </footer>
      </div>
    </div>
  );
}

export default PaperEditModal;
