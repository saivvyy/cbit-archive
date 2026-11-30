import { useNavigate, useSearchParams, Link } from "react-router-dom";
import { getOAuthLoginUrl, useAuthContext } from "../utils/auth";
import { useTheme } from "../utils/theme";
import { makeRequest } from "../utils/backend";
import { useEffect, useState, useRef } from "react";
import { Header } from "../components/Common/Common";
import { FaShieldHalved, FaTriangleExclamation, FaCircleCheck, FaArrowRotateRight, FaArrowLeft, FaGithub } from "react-icons/fa6";
import "./styles/admin_dashboard.scss";

type OAuthState =
	| "processing"
	| "success"
	| "unauthorized"
	| "missing_code"
	| "oauth_denied"
	| "server_error";

export default function OAuthPage() {
	const auth = useAuthContext();
	const { theme } = useTheme();
	const navigate = useNavigate();
	const [searchParams] = useSearchParams();

	const [status, setStatus] = useState<OAuthState>("processing");
	const [errorMessage, setErrorMessage] = useState<string>("");
	const hasAttemptedRef = useRef(false);

	const code = searchParams.get("code");
	const oauthError = searchParams.get("error");
	const errorDescription = searchParams.get("error_description");

	const handleCodeExchange = async (authCode: string) => {
		setStatus("processing");
		setErrorMessage("");

		const response = await makeRequest("oauth", "post", { code: authCode });

		if (response.status === "success" && response.data && "token" in response.data) {
			setStatus("success");
			auth.login(response.data["token"]);
			setTimeout(() => {
				navigate("/admin", { replace: true });
			}, 600);
		} else if (response.status_code === 401) {
			setStatus("unauthorized");
			setErrorMessage(response.message || "Your GitHub account is not registered as an administrator.");
		} else {
			setStatus("server_error");
			setErrorMessage(
				response.message || "The authentication server encountered an unexpected error during token exchange."
			);
		}
	};

	useEffect(() => {
		if (auth.isAuthenticated) {
			navigate("/admin", { replace: true });
			return;
		}

		if (oauthError) {
			setStatus("oauth_denied");
			setErrorMessage(
				errorDescription || "GitHub authorization was declined or cancelled."
			);
			return;
		}

		if (!code) {
			setStatus("missing_code");
			return;
		}

		if (!hasAttemptedRef.current) {
			hasAttemptedRef.current = true;
			handleCodeExchange(code);
		}
	}, [code, oauthError, auth.isAuthenticated]);

	const retryExchange = () => {
		if (code) {
			handleCodeExchange(code);
		} else {
			const oauthUrl = getOAuthLoginUrl();
			if (oauthUrl) {
				window.location.assign(oauthUrl);
			} else {
				navigate("/admin");
			}
		}
	};

	const restartLogin = () => {
		const oauthUrl = getOAuthLoginUrl();
		if (oauthUrl) {
			window.location.assign(oauthUrl);
		} else {
			navigate("/admin");
		}
	};

	return (
		<div className="admin-auth-container">
			<Header
				title="Administrator Authentication"
				subtitle="Verifying GitHub OAuth credentials and moderation privileges."
			/>

			<div className="admin-login-card oauth-card">
				<div className="admin-login-icon-badge">
					<img
						src={theme === "dark" ? "/branding/logo-symbol-mono-inverted.svg" : "/branding/logo-symbol-mono.svg"}
						alt="CBIT Archive Emblem"
						className="admin-brand-emblem-img"
						width="28"
						height="28"
					/>
				</div>
				{status === "processing" && (
					<div className="oauth-status-block">
						<div className="admin-spinner-large" role="status" aria-label="Authenticating" />
						<h2 className="admin-login-heading">Authenticating with Server</h2>
						<p className="admin-login-description">
							Exchanging GitHub authorization credentials and verifying administrative permissions...
						</p>
					</div>
				)}

				{status === "success" && (
					<div className="oauth-status-block oauth-success">
						<div className="oauth-status-icon success">
							<FaCircleCheck aria-hidden="true" />
						</div>
						<h2 className="admin-login-heading">Authentication Successful</h2>
						<p className="admin-login-description">
							Administrator privileges confirmed. Redirecting to moderation dashboard...
						</p>
					</div>
				)}

				{status === "unauthorized" && (
					<div className="oauth-status-block oauth-unauthorized">
						<div className="oauth-status-icon warning">
							<FaShieldHalved aria-hidden="true" />
						</div>
						<h2 className="admin-login-heading">Administrator Authorization Required</h2>
						<p className="admin-login-description">
							Your GitHub account authenticated successfully, but it is not authorized to access the
							moderation dashboard.
						</p>
						<div className="oauth-error-callout">
							<p className="error-title">Account Not on Admin Roster</p>
							<p className="error-body">{errorMessage}</p>
							<p className="error-hint">
								Moderation permissions are restricted to repository maintainers listed in the backend
								configuration. If you need access, request an archive maintainer to add your GitHub username.
							</p>
						</div>
						<div className="oauth-button-group">
							<button type="button" onClick={restartLogin} className="admin-github-btn">
								<FaGithub className="btn-icon" aria-hidden="true" />
								<span>Sign In with Different Account</span>
							</button>
							<Link to="/" className="admin-outline-btn">
								<FaArrowLeft aria-hidden="true" />
								<span>Return to Search Archive</span>
							</Link>
						</div>
					</div>
				)}

				{status === "oauth_denied" && (
					<div className="oauth-status-block oauth-error">
						<div className="oauth-status-icon error">
							<FaTriangleExclamation aria-hidden="true" />
						</div>
						<h2 className="admin-login-heading">GitHub Authorization Cancelled</h2>
						<p className="admin-login-description">
							The GitHub authorization request was cancelled or declined.
						</p>
						{errorMessage && (
							<div className="oauth-error-callout">
								<p className="error-body">{errorMessage}</p>
							</div>
						)}
						<div className="oauth-button-group">
							<button type="button" onClick={restartLogin} className="admin-github-btn">
								<FaArrowRotateRight aria-hidden="true" />
								<span>Try Signing In Again</span>
							</button>
							<Link to="/" className="admin-outline-btn">
								<FaArrowLeft aria-hidden="true" />
								<span>Return to Search Archive</span>
							</Link>
						</div>
					</div>
				)}

				{status === "missing_code" && (
					<div className="oauth-status-block oauth-error">
						<div className="oauth-status-icon error">
							<FaTriangleExclamation aria-hidden="true" />
						</div>
						<h2 className="admin-login-heading">Missing Authorization Code</h2>
						<p className="admin-login-description">
							No GitHub OAuth authorization code was provided in the callback URL.
						</p>
						<div className="oauth-button-group">
							<button type="button" onClick={restartLogin} className="admin-github-btn">
								<FaGithub className="btn-icon" aria-hidden="true" />
								<span>Go to Admin Sign In</span>
							</button>
							<Link to="/" className="admin-outline-btn">
								<FaArrowLeft aria-hidden="true" />
								<span>Return to Search Archive</span>
							</Link>
						</div>
					</div>
				)}

				{status === "server_error" && (
					<div className="oauth-status-block oauth-error">
						<div className="oauth-status-icon error">
							<FaTriangleExclamation aria-hidden="true" />
						</div>
						<h2 className="admin-login-heading">Authentication Server Error</h2>
						<p className="admin-login-description">
							The backend server was unable to complete the GitHub OAuth token exchange.
						</p>
						<div className="oauth-error-callout">
							<p className="error-title">Backend Response</p>
							<p className="error-body">{errorMessage}</p>
							<p className="error-hint">
								Check that the backend server is running and that <code>GH_CLIENT_ID</code> and{" "}
								<code>GH_CLIENT_SECRET</code> match the GitHub OAuth application.
							</p>
						</div>
						<div className="oauth-button-group">
							<button type="button" onClick={retryExchange} className="admin-github-btn">
								<FaArrowRotateRight aria-hidden="true" />
								<span>Retry Authentication</span>
							</button>
							<Link to="/" className="admin-outline-btn">
								<FaArrowLeft aria-hidden="true" />
								<span>Return to Search Archive</span>
							</Link>
						</div>
					</div>
				)}
			</div>
		</div>
	);
}
