import { useState } from 'react';
import { Link, useLocation } from 'react-router-dom';
import { FaBars, FaXmark, FaSun, FaMoon } from 'react-icons/fa6';
import { MdLogout } from 'react-icons/md';
import { useAuthContext } from '../../utils/auth';
import { useTheme } from '../../utils/theme';
import './styles/common_styles.scss';

export function Navbar() {
  const location = useLocation();
  const auth = useAuthContext();
  const { theme, toggleTheme } = useTheme();
  const [mobileMenuOpen, setMobileMenuOpen] = useState(false);

  const isActive = (path: string) => {
    if (path === '/') return location.pathname === '/';
    return location.pathname.startsWith(path);
  };

  const closeMobile = () => setMobileMenuOpen(false);

  return (
    <header className="site-header">
      <div className="header-inner">
        {/* Brand / Archival Wordmark */}
        <Link to="/" className="header-brand" onClick={closeMobile} aria-label="CBIT Question Paper Archive Home">
          <img
            src={theme === 'dark' ? '/branding/logo-symbol-mono-inverted.svg' : '/branding/logo-symbol-mono.svg'}
            alt="CBIT Archive Emblem"
            className="brand-symbol-img"
            width="32"
            height="32"
          />
          <div className="brand-titles">
            <span className="brand-name">CBIT Archive</span>
            <span className="brand-sub">Question Papers</span>
          </div>
        </Link>

        {/* Desktop Navigation */}
        <nav className="nav-desktop" aria-label="Main Navigation">
          <Link
            to="/"
            className={`nav-link ${isActive('/') ? 'active' : ''}`}
          >
            Search Archive
          </Link>
          <Link
            to="/upload"
            className={`nav-link ${isActive('/upload') ? 'active' : ''}`}
          >
            Deposit Papers
          </Link>
          {auth.isAuthenticated ? (
            <div className="admin-menu-cluster">
              <Link
                to="/admin"
                className={`nav-link ${isActive('/admin') ? 'active' : ''}`}
              >
                Admin
              </Link>
              <button
                type="button"
                className="nav-logout-btn"
                onClick={() => auth.logout()}
                title="Log out of admin session"
              >
                <MdLogout aria-hidden="true" />
                <span>Logout</span>
              </button>
            </div>
          ) : (
            <Link
              to="/admin"
              className={`nav-link admin-quiet ${isActive('/admin') ? 'active' : ''}`}
            >
              Admin
            </Link>
          )}

          {/* Theme Toggle Button (Desktop) */}
          <button
            type="button"
            className="theme-toggle-btn"
            onClick={toggleTheme}
            aria-label={`Switch to ${theme === 'light' ? 'dark' : 'light'} theme`}
            title={`Switch to ${theme === 'light' ? 'dark' : 'light'} theme`}
          >
            {theme === 'light' ? <FaMoon aria-hidden="true" /> : <FaSun aria-hidden="true" />}
          </button>
        </nav>

        {/* Mobile Header Controls */}
        <div className="mobile-header-actions">
          <button
            type="button"
            className="theme-toggle-btn"
            onClick={toggleTheme}
            aria-label={`Switch to ${theme === 'light' ? 'dark' : 'light'} theme`}
            title={`Switch to ${theme === 'light' ? 'dark' : 'light'} theme`}
          >
            {theme === 'light' ? <FaMoon aria-hidden="true" /> : <FaSun aria-hidden="true" />}
          </button>

          <button
            type="button"
            className="mobile-nav-toggle"
            onClick={() => setMobileMenuOpen(!mobileMenuOpen)}
            aria-expanded={mobileMenuOpen}
            aria-label="Toggle navigation menu"
          >
            {mobileMenuOpen ? <FaXmark /> : <FaBars />}
          </button>
        </div>
      </div>

      {/* Mobile Navigation Drawer */}
      {mobileMenuOpen && (
        <nav className="mobile-nav-drawer" aria-label="Mobile Navigation">
          <Link
            to="/"
            className={`mobile-nav-link ${isActive('/') ? 'active' : ''}`}
            onClick={closeMobile}
          >
            Search Archive
          </Link>
          <Link
            to="/upload"
            className={`mobile-nav-link ${isActive('/upload') ? 'active' : ''}`}
            onClick={closeMobile}
          >
            Deposit Papers
          </Link>
          {auth.isAuthenticated ? (
            <>
              <Link
                to="/admin"
                className={`mobile-nav-link ${isActive('/admin') ? 'active' : ''}`}
                onClick={closeMobile}
              >
                Admin Dashboard
              </Link>
              <Link
                to="/admin/trash"
                className="mobile-nav-link"
                onClick={closeMobile}
              >
                Trash Archive
              </Link>
              <button
                type="button"
                className="mobile-logout-btn"
                onClick={() => {
                  closeMobile();
                  auth.logout();
                }}
              >
                <MdLogout aria-hidden="true" />
                <span>Logout</span>
              </button>
            </>
          ) : (
            <Link
              to="/admin"
              className="mobile-nav-link"
              onClick={closeMobile}
            >
              Admin
            </Link>
          )}
        </nav>
      )}
    </header>
  );
}

interface IHeaderProps {
  title: string;
  subtitle: string;
  link?: {
    to?: string;
    onClick?: React.MouseEventHandler;
    icon?: any;
    text?: string;
    button_text: string;
  };
}

export function Header(props: IHeaderProps) {
  return (
    <div className="view-header">
      <div className="view-header-content">
        <h1 className="view-title">{props.title}</h1>
        {props.subtitle && <p className="view-subtitle">{props.subtitle}</p>}
      </div>
      {props.link && (
        <div className="view-header-action">
          {props.link.to ? (
            <Link to={props.link.to} className="view-action-btn">
              {props.link.icon && <props.link.icon className="btn-icon" aria-hidden="true" />}
              <span>{props.link.button_text}</span>
            </Link>
          ) : (
            <button
              type="button"
              onClick={props.link.onClick}
              className="view-action-btn"
            >
              {props.link.icon && <props.link.icon className="btn-icon" aria-hidden="true" />}
              <span>{props.link.button_text}</span>
            </button>
          )}
        </div>
      )}
    </div>
  );
}

export function Footer() {
  const { theme } = useTheme();

  return (
    <footer className="site-footer" role="contentinfo">
      <div className="footer-container">
        {/* Upper: Brand & Navigation */}
        <div className="footer-top">
          {/* Section 1: Brand */}
          <div className="footer-brand-section">
            <Link to="/" className="footer-logo-link" aria-label="CBIT Question Paper Archive Home">
              <img
                src={theme === 'dark' ? '/branding/logo-horizontal-dark.svg' : '/branding/logo-horizontal.svg'}
                alt="CBIT Archive"
                className="footer-logo-img"
                height="28"
              />
            </Link>
            <p className="footer-description">
              A student-maintained archive of question papers to make exam preparation easier.
            </p>
            <p className="footer-disclaimer">
              An independent student initiative. Not affiliated with or endorsed by CBIT.
            </p>
          </div>

          {/* Section 2: Navigation */}
          <div className="footer-nav-section">
            <h3 className="footer-nav-heading">Navigation</h3>
            <ul className="footer-nav-list">
              <li>
                <Link to="/" className="footer-nav-link">Search Archive</Link>
              </li>
              <li>
                <Link to="/upload" className="footer-nav-link">Deposit Papers</Link>
              </li>
              <li>
                <Link to="/admin" className="footer-nav-link">Admin</Link>
              </li>
            </ul>
          </div>
        </div>

        {/* Section 3: Copyright & Academic Legal Notice */}
        <div className="footer-bottom">
          <div className="footer-legal-primary">
            <span>© 2026 CBIT Archive. All rights reserved.</span>
            <span className="footer-legal-separator" aria-hidden="true">•</span>
            <span>Independent student archive</span>
          </div>
          <p className="footer-legal-secondary">
            Question papers are shared for educational and academic reference purposes.
          </p>
        </div>
      </div>
    </footer>
  );
}
