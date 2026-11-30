import { useState } from "react";
import { UploadInstructions } from "../components/Upload/UploadInstructions";
import toast from "react-hot-toast";
import { IQuestionPaperFile } from "../types/question_paper";
import { isQPValid } from "../utils/validateInput";
import { makeRequest } from "../utils/backend";
import { sanitizeQP } from "../utils/autofillData";
import "./styles/upload_page.scss";
import { UploadForm } from "../components/Upload/UploadForm";

export default function UploadPage() {
    let MAX_UPLOAD_LIMIT = parseInt(import.meta.env.VITE_MAX_UPLOAD_LIMIT);
    if (isNaN(MAX_UPLOAD_LIMIT) || MAX_UPLOAD_LIMIT < 1) {
        MAX_UPLOAD_LIMIT = 10;
    }

    const [uploading, setUploading] = useState(false);

    const handleUpload = async (
        qPapers: IQuestionPaperFile[]
    ): Promise<string[] | boolean> => {
        if (qPapers.length > MAX_UPLOAD_LIMIT) {
            toast.error(`Maximum ${MAX_UPLOAD_LIMIT} files allowed per upload`);
            return false;
        }

        const allValid = qPapers.every((qp) => isQPValid(qp));

        if (!allValid) {
            toast.error("Please provide complete and valid course details for all files");
            return false;
        }

        if (!uploading) {
            try {
                const formData = new FormData();
                const numPapers = qPapers.length;
                const file_details: {
                    course_code: string;
                    course_name: string;
                    year: number;
                    exam: string;
                    semester: string;
                    branch: string;
                    regulation: string;
                    academic_year: string;
                    note: string;
                    filename: string;
                    session?: string;
                    exam_set?: string;
                    variant?: string;
                }[] = [];

                for (const qp of qPapers) {
                    const sanitized = await sanitizeQP(qp);
                    const {
                        file,
                        course_code,
                        course_name,
                        year,
                        exam,
                        semester,
                        branch,
                        regulation,
                        academic_year,
                        note,
                        session,
                        exam_set,
                        variant,
                    } = sanitized;

                    formData.append("files", file, file.name);

                    file_details.push({
                        course_code,
                        course_name,
                        year,
                        exam,
                        semester: semester.toString(),
                        branch,
                        regulation,
                        academic_year,
                        note,
                        filename: file.name,
                        session,
                        exam_set,
                        variant,
                    });
                }

                formData.append("file_details", JSON.stringify(file_details));

                setUploading(true);

                const toastId = toast.loading("Depositing question papers...");

                const response = await makeRequest("upload", "post", formData);

                setUploading(false);

                if (response.status === "success" && Array.isArray(response.data)) {
                    const statuses = response.data;
                    const succeeded = statuses.filter((s) => s.status === "success");
                    const failed = statuses.filter((s) => s.status === "error");

                    if (failed.length > 0) {
                        for (const f of failed) {
                            toast.error(`${f.filename}: ${f.message}`, { duration: 6000 });
                        }
                    }

                    if (succeeded.length > 0) {
                        toast.success(
                            `Deposited ${succeeded.length} question ${
                                succeeded.length === 1 ? "paper" : "papers"
                            } for archival review. Submissions appear in the archive once approved.`,
                            { id: toastId, duration: 6000 }
                        );
                    } else {
                        toast.dismiss(toastId);
                    }

                    return succeeded.map((s) => s.filename);
                } else if (response.status === "success") {
                    toast.success(
                        `Deposited ${numPapers} question ${
                            numPapers === 1 ? "paper" : "papers"
                        } for archival review. Submissions appear in the archive once approved.`,
                        { id: toastId, duration: 6000 }
                    );

                    return true;
                } else {
                    toast.error(
                        `Error: ${response.message || "Failed to upload files"}`,
                        { id: toastId }
                    );

                    return false;
                }
            } catch (e: any) {
                setUploading(false);
                toast.error(
                    `Error uploading files: ${e.message || "Internal error"}`
                );

                return false;
            }
        }

        return false;
    };

    return (
        <div id="upload-page">
            <div className="upload-page-header">
                <h1 className="upload-page-title">Deposit to the Archive</h1>
                <p className="upload-page-desc">
                    Preserve past mid-semester and semester-end examination papers for future students. Every deposited paper enriches our shared institutional repository.
                </p>
            </div>

            <div className="upload-layout-grid">
                <div className="upload-main-area">
                    <UploadForm
                        max_upload_limit={MAX_UPLOAD_LIMIT}
                        uploading={uploading}
                        handleUpload={handleUpload}
                    />
                </div>
                <div className="upload-side-area">
                    <UploadInstructions />
                </div>
            </div>
        </div>
    );
}
