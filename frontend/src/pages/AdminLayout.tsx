import { getOAuthLoginUrl, useAuthContext } from "../utils/auth";
import { useTheme } from "../utils/theme";
import { Header } from "../components/Common/Common";
import { MdLogout } from "react-icons/md";
import { FaGithub, FaShieldHalved, FaArrowLeft } from "react-icons/fa6";
import { Link, Outlet } from "react-router-dom";
import "./styles/admin_dashboard.scss";

function AdminLayout() {
  const auth = useAuthContext();
  const { theme } = useTheme();
  const oauthUrl = getOAuthLoginUrl();

  if (auth.isCheckingAuth) {
    return (
      <div className="admin-status-screen">
        <div className="admin-status-card">
          <div className="admin-spinner-large" role="status" aria-label="Loading" />
          <h2 className="admin-status-title">Verifying Administrator Session</h2>
          <p className="admin-status-desc">Validating credentials against the archive repository...</p>
        </div>
      </div>
    );
  }

  if (!auth.isAuthenticated) {
    return (
      <div className="admin-auth-container">
        <Header
          title="Administrator Access"
          subtitle="Restricted moderation portal for reviewing and cataloging question paper submissions."
        />

        <div className="admin-login-card">
          <div className="admin-login-icon-badge">
            <img
              src={theme === "dark" ? "/branding/logo-symbol-mono-inverted.svg" : "/branding/logo-symbol-mono.svg"}
              alt="CBIT Archive Emblem"
              className="admin-brand-emblem-img"
              width="28"
              height="28"
            />
          </div>

          <h2 className="admin-login-heading">Sign In to Moderation Dashboard</h2>
          <p className="admin-login-description">
            Submissions undergo administrative verification before indexing. Sign in with an authorized
            GitHub account to review pending uploads, edit metadata, and publish question papers to the archive.
          </p>

          {oauthUrl ? (
            <div className="admin-login-actions">
              <a
                href={oauthUrl}
                className="admin-github-btn"
                id="admin-github-login-btn"
              >
                <FaGithub className="btn-icon" aria-hidden="true" />
                <span>Continue with GitHub</span>
              </a>
              <span className="admin-login-note">
                Access is restricted to authorized archive moderators.
              </span>
            </div>
          ) : (
            <div className="admin-oauth-unconfigured">
              <div className="admin-oauth-alert-badge">Configuration Required</div>
              <p className="admin-oauth-alert-title">GitHub OAuth Not Configured</p>
              <p className="admin-oauth-alert-text">
                The GitHub OAuth Client ID (<code>VITE_GH_OAUTH_CLIENT_ID</code>) is not set in{" "}
                <code>frontend/.env.development</code>.
              </p>
              <p className="admin-oauth-alert-subtext">
                To enable administrator sign-in, register a GitHub OAuth application with callback URL{" "}
                <code>{typeof window !== "undefined" ? window.location.origin : "http://localhost:5173"}/oauth</code>{" "}
                and configure <code>VITE_GH_OAUTH_CLIENT_ID</code> in <code>frontend/.env.development</code> and{" "}
                <code>GH_CLIENT_ID</code> / <code>GH_CLIENT_SECRET</code> in <code>backend/.env</code>.
              </p>
              <button
                type="button"
                className="admin-github-btn disabled"
                disabled
                title="GitHub OAuth Client ID is not configured"
              >
                <FaGithub className="btn-icon" aria-hidden="true" />
                <span>GitHub Sign-In Unavailable</span>
              </button>
            </div>
          )}

          <div className="admin-login-footer">
            <Link to="/" className="admin-back-link">
              <FaArrowLeft aria-hidden="true" />
              <span>Return to Public Search Archive</span>
            </Link>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div id="admin-dashboard">
      <Header
        title="Admin Moderation Dashboard"
        subtitle="Review, moderate, and manage uploaded question paper submissions."
        link={{
          onClick: (e) => {
            e.preventDefault();
            auth.logout();
          },
          text: "End current administrator session?",
          button_text: "Logout",
          icon: MdLogout,
        }}
      />

      <Outlet />
    </div>
  );
}

export default AdminLayout;
