import { useEffect, useState, useRef } from "react";
import { useAuthContext } from "../utils/auth";
import { makeRequest } from "../utils/backend";
import { IAdminDashboardQP } from "../types/question_paper";

import "./styles/admin_dashboard.scss";
import { QPCard } from "../components/AdminDashboard/QPCard";
import PaperEditModal from "../components/Common/PaperEditModal";
import toast from "react-hot-toast";
import { IExtractedDetails } from "../utils/autofillData";
import { FaX, FaTriangleExclamation, FaArrowRotateRight, FaInbox } from "react-icons/fa6";
import { Link, useSearchParams } from "react-router-dom";
import { formatCourseTitle } from "../utils/formatCourseTitle";
import { notifyArchiveStatsUpdated } from "../utils/statsSync";

type SelectedPaper =
  | {
      type: "unapproved";
      index: number;
    }
  | {
      type: "external";
      data: IAdminDashboardQP;
    };

function AdminDashboard() {
	const auth = useAuthContext();
	const [unapprovedPapers, setUnapprovedPapers] = useState<
		IAdminDashboardQP[]
	>([]);
	const [awaitingResponse, setAwaitingResponse] = useState<boolean>(false);
	const [fetchError, setFetchError] = useState<string | null>(null);
	const [ocrDetails] = useState<
		Map<number, IExtractedDetails>
	>(new Map());

	const [selectedQPaper, setSelectedQPaper] = useState<SelectedPaper | null>(
    null
  );

  const [searchParams, setSearchParams] = useSearchParams();
  const justApprovedIdRef = useRef<number | null>(null);

  const paperRef =
    selectedQPaper === null
      ? null
      : selectedQPaper.type === "unapproved"
      ? unapprovedPapers[selectedQPaper.index]
      : selectedQPaper.data;

	const handlePaperEdit = async (qp: IAdminDashboardQP, replace: number[]): Promise<boolean> => {
		try {
			const response = await makeRequest(
				"edit",
				"post",
				{
					...qp,
					replace,
				},
				auth.jwt,
			);

			if (response.status === "success") {
				if (qp.approve_status) {
					// Mark ID as just approved to prevent race condition in [searchParams, unapprovedPapers] effect
					justApprovedIdRef.current = qp.id;

					// 1. Remove paper from unapproved moderation queue
					setUnapprovedPapers((papers) => papers.filter((p) => p.id !== qp.id));

					// 2. Dismiss workspace and clear edit parameter from URL
					setSelectedQPaper(null);
					setSearchParams({}, { replace: true });

					// 3. Show publication confirmation toast
					toast.success(
						`Question paper "${qp.course_code} - ${formatCourseTitle(qp.course_name)}" approved and published to archive.`,
					);
					notifyArchiveStatsUpdated();
				} else {
					toast.success(response.message || "Paper details updated successfully.");
					setUnapprovedPapers((papers) => {
						const newPapers = [...papers];

						if (selectedQPaper && selectedQPaper.type === "unapproved") {
							newPapers[selectedQPaper.index] = {
								...qp,
							};
						} else {
							return papers;
						}

						return newPapers;
					});
				}
				return true;
			} else if (response.status_code === 401) {
				toast.error("Administrator session expired. Please sign in again.");
				auth.logout(true);
				return false;
			} else {
				toast.error(
					`Approval error: ${response.message || "Failed to update paper"} (${response.status_code})`,
				);
				return false;
			}
		} catch (err: any) {
			toast.error(`Approval error: ${err?.message || "Network request failed"}`);
			return false;
		}
	};

	const fetchUnapprovedPapers = async () => {
		setAwaitingResponse(true);
		setFetchError(null);
		const papers = await makeRequest("unapproved", "get", null, auth.jwt);

		if (papers.status === "success") {
			setUnapprovedPapers(papers.data);
		} else if (papers.status_code === 401) {
			toast.error("Administrator session expired or unauthorized. Please sign in again.");
			auth.logout(true);
		} else {
			setFetchError(papers.message || "Failed to load moderation queue from server.");
			toast.error(`Could not load moderation queue: ${papers.message}`);
		}

		setAwaitingResponse(false);
	};

	const fetchPaper = async (id: number) => {
    setAwaitingResponse(true);
    const response = await makeRequest("details", "get", { id }, auth.jwt);

    if (response.status === "success") {
      setSelectedQPaper({
        type: "external",
        data: response.data,
      });
    } else if (response.status_code === 401) {
      toast.error("Administrator session expired. Please sign in again.");
      auth.logout(true);
    } else {
      toast.error(
        `Could not fetch details for paper with id:${id}`
      );
      setSearchParams({});
    }

    setAwaitingResponse(false);
  };


	const handlePaperDelete = async (deleteQp: IAdminDashboardQP) => {
		const deleteInterval = 8;
		let toastId: string | null = null;

		const deleteTimeout = setTimeout(async () => {
			const response = await makeRequest(
				"delete",
				"post",
				{ id: deleteQp.id },
				auth.jwt,
			);

			if (response.status === "success") {
				if (toastId !== null)
					toast.success(`${response.message} (id: ${deleteQp.id})`, { id: toastId });

				setUnapprovedPapers((papers) => {
					return papers.filter((qp) => qp != deleteQp);
				});
				notifyArchiveStatsUpdated();
			} else {
				if (toastId !== null)
					toast.error(
						`Delete error: ${response.message} (${response.status_code})`,
						{ id: toastId },
					);
			}
		}, deleteInterval * 1000);

		const onAbort = () => {
			clearTimeout(deleteTimeout);

			if (toastId !== null) {
				toast.success(`Aborted paper deletion (id: ${deleteQp.id})`, {
					id: toastId,
				});
				toastId = null;
			}
		};

		toastId = toast.loading(
			<div className="delete-toast">
				<p>
					Deleting paper {formatCourseTitle(deleteQp.course_name)} (id: {deleteQp.id}) in {deleteInterval}s.
				</p>
				<button onClick={onAbort}><FaX />Cancel</button>
			</div>,
			{ duration: (deleteInterval + 1) * 1000 },
		);
	};

	useEffect(() => {
		const editParam = searchParams.get("edit");
		if (!editParam) {
			setSelectedQPaper(null);
			return;
		}

		const id = +editParam;
		if (id && !Number.isNaN(id) && id > 0) {
			// If this paper was just approved and published, do not reopen it
			if (justApprovedIdRef.current === id) {
				justApprovedIdRef.current = null;
				setSelectedQPaper(null);
				setSearchParams({}, { replace: true });
				return;
			}

			const paper = unapprovedPapers.find((qp) => qp.id === id);

			if (paper) {
				setSelectedQPaper({
					type: "unapproved",
					index: unapprovedPapers.indexOf(paper),
				});
			} else {
				fetchPaper(id);
			}
		} else {
			toast.error(`Invalid id (${editParam}).`);
			setSearchParams({}, { replace: true });
		}
	}, [searchParams, unapprovedPapers]);

	const openUnapproved = (index: number | null) => {
		if (index === null) {
			setSelectedQPaper(null);
			setSearchParams({}, { replace: true });
			return;
		}

		const paper = unapprovedPapers[index];
		setSearchParams({ edit: paper.id.toString() });
	};
	

	useEffect(() => {
			fetchUnapprovedPapers();
	}, []);

	return (
		<>
			<div className="dashboard-container">
				{awaitingResponse && unapprovedPapers.length === 0 ? (
					<div className="admin-loading-card">
						<div className="admin-spinner-large" role="status" aria-label="Loading submissions" />
						<h3 className="admin-loading-title">Loading Moderation Queue</h3>
						<p className="admin-loading-sub">Fetching pending submissions from archive server...</p>
					</div>
				) : (
					<>
						<div className="side-panel">
							<p>
								<b>Unapproved papers</b>:{" "}
								{unapprovedPapers.length}
							</p>
						</div>
						<div className="papers-panel">
							{fetchError ? (
								<div className="admin-queue-error-card">
									<div className="admin-card-icon error">
										<FaTriangleExclamation aria-hidden="true" />
									</div>
									<h3 className="admin-card-heading">Failed to Load Submissions</h3>
									<p className="admin-card-desc">{fetchError}</p>
									<button
										type="button"
										onClick={fetchUnapprovedPapers}
										className="admin-retry-btn"
									>
										<FaArrowRotateRight aria-hidden="true" />
										<span>Retry Connection</span>
									</button>
								</div>
							) : unapprovedPapers.length === 0 ? (
								<div className="admin-queue-empty-card">
									<div className="admin-card-icon empty">
										<FaInbox aria-hidden="true" />
									</div>
									<h3 className="admin-card-heading">Moderation Queue is Empty</h3>
									<p className="admin-card-desc">
										All uploaded question papers have been reviewed and published to the public archive.
									</p>
									<Link to="/upload" className="admin-outline-btn">
										<span>Deposit New Paper</span>
									</Link>
								</div>
							) : (
								unapprovedPapers.map((paper, i) => (
									<QPCard
										onEdit={(e) => {
											e.preventDefault();
											openUnapproved(i);
										}}
										onDelete={(e) => {
											e.preventDefault();
											handlePaperDelete(paper);
										}}
										qPaper={paper}
										hasOcr={ocrDetails.has(paper.id)}
										key={paper.id || i}
									/>
								))
							)}
						</div>
					</>
				)}
			</div>

			{paperRef && selectedQPaper != null && (
        <PaperEditModal
          onClose={() => openUnapproved(null)}
          onDelete={(e) => {
            e.preventDefault();
            handlePaperDelete(paperRef);
            openUnapproved(null);
          }}
          selectNext={
            selectedQPaper.type === "unapproved" &&
            selectedQPaper.index < unapprovedPapers.length - 1
              ? () => {
                  openUnapproved(selectedQPaper.index + 1);
                }
              : null
          }
          selectPrev={
            selectedQPaper.type === "unapproved" && selectedQPaper.index > 0
              ? () => {
                  openUnapproved(selectedQPaper.index - 1);
                }
              : null
          }
          qPaper={paperRef}
          updateQPaper={(qp, replace) => handlePaperEdit(qp, replace)}
          ocrDetails={ocrDetails.get(paperRef.id)}
          editPaper={(id) => setSearchParams({ edit: id.toString() })}
        />
      )}
		</>
	);
}

export default AdminDashboard;