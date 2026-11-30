import { createRef, MouseEventHandler, useEffect, useRef, useState } from "react";
import toast from "react-hot-toast";
import { IQuestionPaperFile } from "../../types/question_paper";
import { FileCard } from "./FileCard";
import Spinner from "../Spinner/Spinner";
import { FaPlus, FaCloudArrowUp } from "react-icons/fa6";
import { isQPValid } from "../../utils/validateInput";
import { UploadDragAndDrop } from "./UploadDragAndDrop";
import PaperEditModal from "../Common/PaperEditModal";
import { autofillData, ExtractionProvenance, mergeUserEditedFields } from "../../utils/autofillData";
import { processNewUploadFiles } from "../../utils/uploadQueue";
import './styles/upload_form.scss';

interface IUploadFormProps {
  max_upload_limit: number;
  uploading: boolean;
  handleUpload: (qpapers: IQuestionPaperFile[]) => Promise<string[] | boolean>;
}

export interface UploadFileData {
  qp: IQuestionPaperFile;
  ocr: boolean;
  provenance?: ExtractionProvenance;
  userEdited?: boolean;
}

export function UploadForm(props: IUploadFormProps) {
  const [qPapers, setQPapers] = useState<UploadFileData[]>([]);
  const [selectedQPaper, setSelectedQPaper] = useState<IQuestionPaperFile | null>(null);
  const [ocrLoopOn, setOcrLoopOn] = useState<boolean>(false);
  const [processingComplete, setProcessingComplete] = useState<boolean>(false);
  const [currentOcrPaper, setCurrentOcrPaper] = useState<UploadFileData | null>(null);
  const [isDraggingOver, setIsDraggingOver] = useState<boolean>(false);

  const dragCounterRef = useRef<number>(0);
  const qPapersRef = useRef<UploadFileData[]>(qPapers);
  const inFlightRef = useRef<Set<string>>(new Set());

  useEffect(() => {
    qPapersRef.current = qPapers;
  }, [qPapers]);

  const addQPapers = (newFiles: File[]) => {
    const currentFilenames = qPapersRef.current.map((p) => p.qp.file.name);
    const result = processNewUploadFiles(newFiles, currentFilenames, props.max_upload_limit);

    if (result.feedbackMessage) {
      toast.error(result.feedbackMessage);
    } else if (result.warningMessages.length > 0) {
      toast.error(result.warningMessages[0]);
    }

    if (result.acceptedFiles.length === 0) {
      return;
    }

    setQPapers((prevQPs) => {
      const remainingSlots = Math.max(0, props.max_upload_limit - prevQPs.length);
      const toAdd = result.acceptedFiles.slice(0, remainingSlots);
      if (toAdd.length === 0) return prevQPs;

      const newQPs: UploadFileData[] = toAdd.map((file) => ({
        ocr: false,
        qp: {
          file,
          course_code: '',
          course_name: '',
          year: new Date().getFullYear(),
          semester: '',
          exam: '',
          note: '',
          branch: '',
          regulation: '',
          academic_year: ''
        }
      }));

      const updated = [...prevQPs, ...newQPs];
      qPapersRef.current = updated;
      return updated;
    });

    setProcessingComplete(false);
  };

  const ocrDetailsLoop = async () => {
    if (!ocrLoopOn) {
      setOcrLoopOn(true);

      const ocrRequests = qPapersRef.current.filter((paper) => !paper.ocr && !inFlightRef.current.has(paper.qp.file.name));
      if (ocrRequests.length === 0) {
        setProcessingComplete(true);
        return setOcrLoopOn(false);
      } else {
        setProcessingComplete(false);
      }

      const request = ocrRequests[0];
      const filename = request.qp.file.name;
      inFlightRef.current.add(filename);

      try {
        setCurrentOcrPaper(request);
        const data = await autofillData(filename, request.qp.file);

        setQPapers((currentPapers) =>
          currentPapers.map((file) => {
            if (file.qp.file === request.qp.file) {
              const { provenance, ...fields } = data;
              // If user edited before extraction finished, preserve fields user explicitly provided
              const mergedQp: IQuestionPaperFile = mergeUserEditedFields(file.qp, fields, Boolean(file.userEdited));

              return {
                qp: mergedQp,
                ocr: true,
                provenance: provenance || { method: 'browser_ocr', fallback_used: true },
                userEdited: file.userEdited,
              };
            }
            return file;
          })
        );
      } catch (err) {
        console.error("Autofill extraction error:", err);
        setQPapers((currentPapers) =>
          currentPapers.map((file) =>
            file.qp.file === request.qp.file
              ? {
                  ...file,
                  ocr: true,
                  provenance: {
                    method: 'browser_ocr',
                    fallback_used: true,
                  },
                }
              : file
          )
        );
      } finally {
        inFlightRef.current.delete(filename);
        setCurrentOcrPaper(null);
        setOcrLoopOn(false);
      }
    }
  };

  useEffect(() => {
    ocrDetailsLoop();
  }, [qPapers, setCurrentOcrPaper]);

  const removeQPaper = (filename: string) => {
    inFlightRef.current.delete(filename);
    setQPapers((prevQPs) => {
      const updated = prevQPs.filter((qp) => qp.qp.file.name !== filename);
      qPapersRef.current = updated;
      return updated;
    });
  };

  const clearAllPapers = () => {
    inFlightRef.current.clear();
    qPapersRef.current = [];
    setQPapers([]);
  };

  const updateQPaper = (updated: IQuestionPaperFile) => {
    const updateData = qPapers.map((qp) => {
      if (qp.qp.file.name === updated.file.name) {
        const resolvedProvenance = qp.provenance
          ? {
              ...qp.provenance,
              uncertain_fields: [],
              conflicts: undefined,
            }
          : qp.provenance;
        return {
          ocr: qp.ocr,
          qp: updated,
          provenance: resolvedProvenance,
          userEdited: true,
        };
      }
      return qp;
    });
    setQPapers(updateData);
    setSelectedQPaper(null);
  };

  const onUpload: MouseEventHandler = async (e) => {
    e.preventDefault();
    const result = await props.handleUpload(qPapers.map((qp) => qp.qp));
    if (Array.isArray(result)) {
      if (result.length > 0) {
        setQPapers((prevQPs) => {
          const remaining = prevQPs.filter((qp) => !result.includes(qp.qp.file.name));
          qPapersRef.current = remaining;
          return remaining;
        });
      }
    } else if (result === true) {
      qPapersRef.current = [];
      setQPapers([]);
    }
  };

  const fileInputRef = useRef<HTMLInputElement>(null);

  const openFileDialog: MouseEventHandler = (e) => {
    e.stopPropagation();
    if (qPapers.length >= props.max_upload_limit) {
      toast.error(`You can upload a maximum of ${props.max_upload_limit} papers per batch. The upload queue is already full.`);
      return;
    }
    fileInputRef.current?.click();
  };

  const onFileInputChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    e.preventDefault();
    if (e.target) {
      const newFiles = Array.from((e.target as HTMLInputElement).files || []);
      if (newFiles.length > 0) {
        addQPapers(newFiles);
      }
      e.target.value = '';
    }
  };

  const handleContainerDragEnter = (e: React.DragEvent) => {
    e.preventDefault();
    e.stopPropagation();
    dragCounterRef.current++;
    if (dragCounterRef.current === 1) {
      setIsDraggingOver(true);
    }
  };

  const handleContainerDragOver = (e: React.DragEvent) => {
    e.preventDefault();
    e.stopPropagation();
  };

  const handleContainerDragLeave = (e: React.DragEvent) => {
    e.preventDefault();
    e.stopPropagation();
    dragCounterRef.current--;
    if (dragCounterRef.current <= 0) {
      dragCounterRef.current = 0;
      setIsDraggingOver(false);
    }
  };

  const handleContainerDrop = (e: React.DragEvent) => {
    e.preventDefault();
    e.stopPropagation();
    dragCounterRef.current = 0;
    setIsDraggingOver(false);

    if (e.dataTransfer && e.dataTransfer.files) {
      const droppedFiles = Array.from(e.dataTransfer.files);
      if (droppedFiles.length > 0) {
        addQPapers(droppedFiles);
      }
      e.dataTransfer.clearData();
    }
  };

  const hasInvalidPapers = qPapers.some((file) => file.ocr && !isQPValid(file.qp));

  return (
    <div
      className={`upload-workflow-container ${isDraggingOver ? "drag-active" : ""}`}
      onDragEnter={handleContainerDragEnter}
      onDragOver={handleContainerDragOver}
      onDragLeave={handleContainerDragLeave}
      onDrop={handleContainerDrop}
    >
      {qPapers.length > 0 ? (
        <div className="selected-files-flow">
          {/* Files List Header Toolbar */}
          <div className="files-header-toolbar">
            <span className="files-count-label">
              Selected Question Papers ({qPapers.length}/{props.max_upload_limit})
            </span>
            <div className="toolbar-actions">
              {qPapers.length < props.max_upload_limit ? (
                <button
                  type="button"
                  className="btn-add-more"
                  onClick={openFileDialog}
                >
                  <FaPlus aria-hidden="true" />
                  <span>Add more</span>
                </button>
              ) : (
                <span className="batch-full-notice" role="status">
                  Batch limit reached ({props.max_upload_limit}/{props.max_upload_limit})
                </span>
              )}
              <button
                type="button"
                className="btn-clear-all"
                onClick={clearAllPapers}
              >
                Clear all
              </button>
            </div>
          </div>

          {/* Files List */}
          <div className="selected-files-list">
            {qPapers.map((file, i) => (
              <FileCard
                key={i}
                file={file}
                removeQPaper={removeQPaper}
                edit={setSelectedQPaper}
                invalidDetails={file.ocr && !isQPValid(file.qp)}
                runningOcr={currentOcrPaper === file}
              />
            ))}
          </div>

          {/* Action Row */}
          <div className="upload-submit-row">
            {hasInvalidPapers && (
              <p className="validation-warning">
                Please complete missing course details before submitting.
              </p>
            )}

            <button
              type="button"
              disabled={!processingComplete || props.uploading || hasInvalidPapers}
              onClick={onUpload}
              className="btn-submit-upload"
            >
              {!processingComplete || props.uploading ? (
                <>
                  <Spinner />
                  <span>{props.uploading ? 'Uploading question papers...' : 'Extracting details...'}</span>
                </>
              ) : (
                <>
                  <FaCloudArrowUp aria-hidden="true" />
                  <span>Deposit {qPapers.length} Question {qPapers.length === 1 ? 'Paper' : 'Papers'} to Archive</span>
                </>
              )}
            </button>
          </div>
        </div>
      ) : (
        !props.uploading && (
          <UploadDragAndDrop
            max_upload_limit={props.max_upload_limit}
            addQPapers={addQPapers}
            openFileDialog={openFileDialog}
          />
        )
      )}

      {selectedQPaper !== null && (
        <PaperEditModal
          onClose={() => setSelectedQPaper(null)}
          qPaper={selectedQPaper}
          updateQPaper={updateQPaper}
          provenance={qPapers.find((p) => p.qp.file.name === selectedQPaper.file.name)?.provenance}
        />
      )}

      <input
        ref={fileInputRef}
        type="file"
        accept=".pdf"
        hidden
        multiple={true}
        onChange={onFileInputChange}
      />
    </div>
  );
}
