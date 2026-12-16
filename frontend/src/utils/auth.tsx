import React, {
	createContext,
	useCallback,
	useContext,
	useEffect,
	useMemo,
	useState,
} from "react";
import { useNavigate } from "react-router-dom";
import { MdLogout } from "react-icons/md";
import { makeRequest } from "./backend";

interface IAuthContext {
	isAuthenticated: boolean;
	isCheckingAuth: boolean;
	jwt: string | null;
	login: (jwt: string) => void;
	logout: (skipConfirm?: boolean) => void;
}

const DEFAULT_AUTH_CONTEXT: IAuthContext = {
	isAuthenticated: false,
	isCheckingAuth: false,
	jwt: null,
	login: () => { },
	logout: () => { }
};

const getLsAuthJwt = () => {
	return localStorage.getItem("jwt");
};

const AuthContext = createContext<IAuthContext>(DEFAULT_AUTH_CONTEXT);

export const useAuthContext = () => useContext(AuthContext);

export function AuthProvider({ children }: { children: React.ReactNode }) {
	const navigate = useNavigate();

	const [jwt, setJwt] = useState<string | null>(getLsAuthJwt);
	const [isAuthenticated, setIsAuthenticated] = useState<boolean>(() => Boolean(getLsAuthJwt()));
	const [isCheckingAuth, setIsCheckingAuth] = useState<boolean>(() => Boolean(getLsAuthJwt()));
	const [showLogoutConfirm, setShowLogoutConfirm] = useState(false);

	const login = (newJwt: string) => {
		localStorage.setItem("jwt", newJwt);
		setJwt(newJwt);
		setIsAuthenticated(true);
		setIsCheckingAuth(false);
	};

	const performLogout = useCallback(() => {
		setShowLogoutConfirm(false);
		localStorage.removeItem("jwt");
		setJwt(null);
		setIsAuthenticated(false);
		setIsCheckingAuth(false);
		navigate('/');
	}, [navigate]);

	const logout = useCallback((skipConfirm = false) => {
		if (skipConfirm) {
			performLogout();
		} else {
			setShowLogoutConfirm(true);
		}
	}, [performLogout]);

	useEffect(() => {
		if (!showLogoutConfirm) return;
		const onKeyDown = (e: KeyboardEvent) => {
			if (e.key === "Escape") {
				setShowLogoutConfirm(false);
			}
		};
		window.addEventListener("keydown", onKeyDown);
		return () => window.removeEventListener("keydown", onKeyDown);
	}, [showLogoutConfirm]);

	const checkAuth = async (token: string) => {
		setIsCheckingAuth(true);
		try {
			const response = await makeRequest('profile', 'get', null, token);
			if (response.status !== 'success') {
				localStorage.removeItem("jwt");
				setJwt(null);
				setIsAuthenticated(false);
			} else {
				setIsAuthenticated(true);
			}
		} catch {
			localStorage.removeItem("jwt");
			setJwt(null);
			setIsAuthenticated(false);
		} finally {
			setIsCheckingAuth(false);
		}
	};

	useEffect(() => {
		const token = getLsAuthJwt();
		if (token) {
			checkAuth(token);
		} else {
			setIsCheckingAuth(false);
		}
	}, []);

	const value = useMemo(
		() => ({
			isAuthenticated,
			isCheckingAuth,
			jwt,
			login,
			logout,
		}),
		[isAuthenticated, isCheckingAuth, jwt, logout],
	);

	return (
		<AuthContext.Provider value={value}>
			{children}
			{showLogoutConfirm && (
				<div
					className="logout-confirm-overlay"
					role="dialog"
					aria-modal="true"
					aria-labelledby="logout-confirm-title"
					onClick={() => setShowLogoutConfirm(false)}
				>
					<div
						className="logout-confirm-dialog"
						onClick={(e) => e.stopPropagation()}
					>
						<div className="logout-confirm-header">
							<div className="logout-confirm-icon" aria-hidden="true">
								<MdLogout />
							</div>
							<h3 id="logout-confirm-title">End Admin Session?</h3>
						</div>
						<p className="logout-confirm-message">
							Are you sure you want to log out of your CBIT Archive administrator session? You will need to sign in again to moderate papers.
						</p>
						<div className="logout-confirm-actions">
							<button
								type="button"
								className="logout-cancel-btn"
								onClick={() => setShowLogoutConfirm(false)}
							>
								Cancel
							</button>
							<button
								type="button"
								className="logout-confirm-btn"
								onClick={performLogout}
							>
								<MdLogout aria-hidden="true" />
								<span>Log Out</span>
							</button>
						</div>
					</div>
				</div>
			)}
		</AuthContext.Provider>
	);
}

export const getOAuthLoginUrl = (): string | null => {
	const clientId = import.meta.env.VITE_GH_OAUTH_CLIENT_ID;
	if (!clientId || clientId.trim() === "") {
		return null;
	}
	const redirectUri = encodeURIComponent(`${window.location.origin}/oauth`);
	return `https://github.com/login/oauth/authorize?client_id=${clientId.trim()}&redirect_uri=${redirectUri}&scope=read:user`;
};

export const OAUTH_LOGIN_URL =
	getOAuthLoginUrl() ||
	`https://github.com/login/oauth/authorize?client_id=${import.meta.env.VITE_GH_OAUTH_CLIENT_ID || ""}`;
