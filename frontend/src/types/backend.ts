import { DuplicateClassification, Exam, IAdminDashboardQP, ISearchResult, Semester } from "./question_paper";

export type AllowedBackendMethods = "get" | "post";

export interface IOkResponse<T> {
	status: "success";
	message: string;
	status_code: 200;
	data: T;
}

export interface IErrorResponse {
	status: "error";
	message: string;
	status_code: number | string;
}

export interface IVisionUnavailableResponse<T = any> {
	status: "vision_unavailable";
	message: string;
	status_code: 200;
	data?: T;
}

export type BackendResponse<T> = IOkResponse<T> | IErrorResponse | IVisionUnavailableResponse<T>;

export interface IVisionExtractedField<T = string> {
	value: T | null;
	confidence?: number | null;
	evidence?: string | null;
	is_uncertain: boolean;
}

export interface IVisionNormalizedMetadata {
	course_code: IVisionExtractedField<string>;
	course_name: IVisionExtractedField<string>;
	regulation: IVisionExtractedField<string>;
	branch: IVisionExtractedField<string>;
	semester: IVisionExtractedField<string>;
	exam: IVisionExtractedField<string>;
	year: IVisionExtractedField<number>;
	academic_year: IVisionExtractedField<string>;
	session: IVisionExtractedField<string>;
	exam_set: IVisionExtractedField<string>;
	variant: IVisionExtractedField<string>;
	note: IVisionExtractedField<string>;
	raw_text?: string | null;
	provider_metadata?: {
		provider_id: string;
		model_name: string;
		duration_ms: number;
		attempts: number;
	} | null;
}

export interface IVisionExecutionMetadata {
	provider_id: string;
	model_name: string;
	duration_ms: number;
	attempts: number;
}

export type IVisionExtractResponseData =
	| {
			status: "success";
			metadata: IVisionNormalizedMetadata;
			execution: IVisionExecutionMetadata;
	  }
	| {
			status: "vision_unavailable";
			reason: string;
	  };


export interface IEndpointTypes {
	search: {
		request: {
			query: string;
			exam?: string;
			branch?: string;
			regulation?: string;
			semester?: string;
			academic_year?: string;
			year?: number;
			session?: string;
			exam_set?: string;
		},
		response: ISearchResult[]
	},
	oauth: {
		request: {
			code: string
		},
		response: {
			token: string
		}
	},
	unapproved: {
		request: null,
		response: IAdminDashboardQP[]
	},
	trash: {
		request: null,
		response: IAdminDashboardQP[]
	},
	details: {
		request: { id: number },
		response: IAdminDashboardQP
	},
	upload: {
		request: FormData,
		response: {
			filename: string;
			status: "success" | "error";
			message: string;
			duplicate_classification?: DuplicateClassification;
		}[]
	},
	edit: {
		request: {
			id: number,
			course_code?: string,
			course_name?: string,
			year?: number,
			semester?: Semester | string,
			exam?: Exam | string,
			note?: string,
			branch?: string,
			regulation?: string,
			academic_year?: string,
			session?: string,
			exam_set?: string,
			variant?: string,
			approve_status?: boolean,
			replace: number[]
		},
		response: {
			id: number;
		}
	},
	delete: {
		request: {
			id: number;
		},
		response: null;
	}
	harddelete: {
		request: {
			ids: number[];
		},
		response: {
			id: number;
			status: "success" | "error";
			message: string;
		}[];
	}
	profile: {
		request: null;
		response: {
			username: string;
			token: string;
		}
	},
	similar: {
		request: {
			course_code: string;
			id?: number;
			regulation?: string;
			year?: number;
			semester?: Semester | '';
			exam?: Exam;
			branch?: string;
			session?: string;
			exam_set?: string;
			variant?: string;
		},
		response: IAdminDashboardQP[];
	},
	stats: {
		request: null;
		response: {
			total_papers: number;
			total_courses: number;
		}
	},
	regulations: {
		request: null | Record<string, never>;
		response: {
			value: string;
			title: string;
		}[];
	},
	"vision/extract": {
		request: FormData;
		response: IVisionExtractResponseData;
	};
}
