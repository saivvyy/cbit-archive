import { FaRegTrashAlt } from "react-icons/fa";
import { IAdminDashboardQP } from "../../types/question_paper";
import { isQPValid, validate } from "../../utils/validateInput";
import { FaFilePdf, FaRegPenToSquare, FaRegSquareCheck, FaRegSquare } from "react-icons/fa6";
import "./styles/qp_card.scss";
import { formatBackendTimestamp } from "../../utils/backend";
import { formatCourseTitle } from "../../utils/formatCourseTitle";
import { openWatermarkedPaper } from "../../utils/watermarkPdf";
import { useState } from "react";

interface IQPCardProps {
    qPaper: IAdminDashboardQP;
    onEdit?: React.MouseEventHandler<HTMLButtonElement>;
    onDelete?: React.MouseEventHandler<HTMLButtonElement>;
    onToggle?: (prev: boolean, event: React.MouseEvent<HTMLDivElement, MouseEvent>) => void;
    hasOcr?: boolean;
}

export function QPCard({ qPaper, onEdit, onDelete, hasOcr, onToggle }: IQPCardProps) {
    const errorMsg = validate(qPaper);
    const isValid = isQPValid(qPaper);

    const [selected, setSelected] = useState<boolean>(false);

    const formatExamPill = (exam: string) => {
        const e = exam.trim().toLowerCase();
        if (e === 'mid1' || e === 'ct1') return 'MID 1';
        if (e === 'mid2' || e === 'ct2') return 'MID 2';
        if (e === 'see') return 'SEE';
        if (e === 'supplementary') return 'SUPPLEMENTARY';
        return exam.toUpperCase();
    };

    return (
        <div className={`qp-card ${qPaper.approve_status ? 'approved' : ''}`}>
            <div className="qp-data">
                <div className="course-name">
                    {`${qPaper.course_code} - ${formatCourseTitle(qPaper.course_name)}`} (id: {qPaper.id})
                    <span className="upload-timestamp">({formatBackendTimestamp(qPaper.upload_timestamp)})</span>
                </div>
                <div className="pills">
                    {hasOcr && <div className="pill">OCR</div>}
                    {qPaper.regulation && <div className="pill">{qPaper.regulation}</div>}
                    {qPaper.branch && <div className="pill">{qPaper.branch}</div>}
                    <div className="pill">{qPaper.year}</div>
                    <div className="pill">{formatExamPill(qPaper.exam)}</div>
                    <div className="pill">{qPaper.semester ? `Sem ${qPaper.semester}` : ''}</div>
                    {qPaper.academic_year && <div className="pill">{qPaper.academic_year}</div>}
                    {qPaper.note !== "" && <div className="pill">{qPaper.note}</div>}
                </div>
                {!isValid &&
                    <p className="error-msg">{Object.values(errorMsg).filter((msg) => msg !== null).join(', ')}</p>
                }
            </div>
            <div className="btn-group">
                <button
                    type="button"
                    className="btn"
                    title="Open Watermarked PDF"
                    onClick={(e) => {
                        e.preventDefault();
                        openWatermarkedPaper(qPaper.filelink);
                    }}
                >
                    <FaFilePdf size="1.5rem" />
                </button>
                {
                    onEdit !== undefined &&
                    <button onClick={onEdit} className="edit-btn btn">
                        <FaRegPenToSquare size="1.5rem" />
                    </button>
                }
                {!qPaper.approve_status && <>
                    {
                        onDelete !== undefined &&
                        <button
                            onClick={onDelete}
                            className="close-btn btn"
                        >
                            <FaRegTrashAlt size="1.5rem" />
                        </button>
                    }
                </>
                }

                {
                    onToggle !== undefined &&
                    <div
                        className={`select-btn btn ${selected ? 'selected' : ''}`}
                        onClick={(e) => {
                            e.stopPropagation();
                            setSelected(!selected);
                            onToggle(selected, e);
                        }}
                        title={"Replace Paper"}
                    >
                        {selected ? <FaRegSquareCheck size="1.5rem" /> : <FaRegSquare size="1.5rem" />}
                    </div>
                }
            </div>
        </div>
    );
};
