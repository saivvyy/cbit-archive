import { IQuestionPaperFile } from "../../types/question_paper";
import { FaFilePdf, FaRegPenToSquare, FaTrashCan } from "react-icons/fa6";
import './styles/file_card.scss';
import { UploadFileData } from "./UploadForm";
import Spinner from "../Spinner/Spinner";
import { formatCourseTitle } from "../../utils/formatCourseTitle";
import {
  validateCourseCode,
  validateExam,
  validateRegulation,
  validateSemester,
  validateYear
} from "../../utils/validateInput";
import { isValidCourseNameCandidate } from "../../utils/ocrInference";

export interface IFileCardProps {
  file: UploadFileData;
  removeQPaper: (filename: string) => void;
  edit: (qp: IQuestionPaperFile) => void;
  invalidDetails: boolean;
  runningOcr: boolean;
}

export function FileCard({ file: { qp: qPaper, ocr, provenance }, removeQPaper, edit, invalidDetails, runningOcr }: IFileCardProps) {
  const formatSize = (bytes: number) => {
    if (!bytes) return '';
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  };

  const formatExamBadge = (exam: string) => {
    const e = exam.trim().toLowerCase();
    if (e === 'mid1' || e === 'ct1' || e === 'class_test_1') return 'MID 1';
    if (e === 'mid2' || e === 'ct2' || e === 'class_test_2') return 'MID 2';
    if (e === 'see' || e === 'endsem') return 'SEE';
    if (e === 'supplementary') return 'SUPPLY';
    return exam.toUpperCase();
  };

  const getMissingFields = (qp: IQuestionPaperFile): string[] => {
    const missing: string[] = [];
    if (!qp.course_code || !validateCourseCode(qp.course_code)) missing.push('Course Code');
    if (!qp.course_name || !isValidCourseNameCandidate(qp.course_name)) missing.push('Course Name');
    if (!qp.regulation || !validateRegulation(qp.regulation)) missing.push('Regulation');
    if (!qp.year || !validateYear(qp.year)) missing.push('Year');
    if (!qp.exam || !validateExam(qp.exam, true)) missing.push('Exam');
    if (!qp.semester || !validateSemester(qp.semester)) missing.push('Semester');
    return missing;
  };

  const missingFields = invalidDetails ? getMissingFields(qPaper) : [];
  const unresolvedTooltip = missingFields.length > 0
    ? `Missing required fields: ${missingFields.join(', ')}. Click Edit to provide.`
    : undefined;

  let unresolvedBadgeText = 'Missing Required Fields';
  if (missingFields.length === 1) {
    unresolvedBadgeText = `Missing ${missingFields[0]}`;
  } else if (missingFields.length === 2) {
    unresolvedBadgeText = `Missing ${missingFields[0]} & ${missingFields[1]}`;
  }

  const hasCourseIdentity = Boolean(
    (qPaper.course_code && validateCourseCode(qPaper.course_code)) ||
    (qPaper.course_name && isValidCourseNameCandidate(qPaper.course_name))
  );

  return (
    <div className={`file-row-item ${invalidDetails ? 'has-error' : ''}`}>
      <div className="file-row-icon">
        <FaFilePdf className="pdf-glyph" aria-hidden="true" />
      </div>

      <div className="file-row-content">
        <div className="file-primary-line">
          <span className="file-name" title={qPaper.file.name}>{qPaper.file.name}</span>
          {qPaper.file.size > 0 && (
            <span className="file-size">{formatSize(qPaper.file.size)}</span>
          )}
          {invalidDetails && (
            <span className="error-flag" title={unresolvedTooltip}>
              {unresolvedBadgeText}
            </span>
          )}
        </div>

        {ocr ? (
          <div className="file-metadata-line">
            {!hasCourseIdentity ? (
              <span className="metadata-undetected">Metadata could not be detected</span>
            ) : (
              <>
                <span className={`course-code-pill ${!qPaper.course_code ? 'missing' : ''}`}>
                  {qPaper.course_code || 'No Code'}
                </span>
                <span
                  className="course-name"
                  title={formatCourseTitle(qPaper.course_name) || undefined}
                >
                  {formatCourseTitle(qPaper.course_name) || 'Course name required'}
                </span>
              </>
            )}
            <div className="meta-badges">
              {Boolean(qPaper.regulation) && <span className="meta-badge">{qPaper.regulation}</span>}
              {Boolean(qPaper.branch) && (
                <span className="meta-badge meta-badge--truncate" title={qPaper.branch}>
                  {qPaper.branch}
                </span>
              )}
              {Boolean(qPaper.year) && <span className="meta-badge">{qPaper.year}</span>}
              {Boolean(qPaper.exam) && <span className="meta-badge">{formatExamBadge(qPaper.exam)}</span>}
              {Boolean(qPaper.semester) && <span className="meta-badge">{`Sem ${qPaper.semester}`}</span>}
              {provenance?.uncertain_fields && provenance.uncertain_fields.length > 0 && (
                <span
                  className="uncertain-review-tag"
                  title={
                    provenance.conflicts && provenance.conflicts.length > 0
                      ? `Conflicting values needing verification: ${provenance.conflicts.map((c) => `${c.field} (${c.visionValue} vs ${c.ocrValue})`).join('; ')}. Uncertain fields: ${provenance.uncertain_fields.join(', ')}`
                      : `Uncertain fields needing verification: ${provenance.uncertain_fields.join(', ')}`
                  }
                >
                  Review Needed
                </span>
              )}
            </div>
          </div>
        ) : (
          <div className="file-processing-line">
            <Spinner />
            <span>{runningOcr ? "Extracting course details..." : "Queued for extraction..."}</span>
          </div>
        )}
      </div>

      <div className="file-row-actions">
        <button
          type="button"
          onClick={() => edit(qPaper)}
          className="btn-edit-details"
          disabled={!ocr}
          title="Edit Details"
        >
          <FaRegPenToSquare aria-hidden="true" />
          <span>Edit</span>
        </button>

        <button
          type="button"
          onClick={() => removeQPaper(qPaper.file.name)}
          disabled={runningOcr}
          className="btn-remove-file"
          title="Remove File"
          aria-label="Remove uploaded file"
        >
          <FaTrashCan aria-hidden="true" />
        </button>
      </div>
    </div>
  );
}
