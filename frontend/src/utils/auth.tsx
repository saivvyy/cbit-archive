import React, {
	createContext,
	useContext,
	useEffect,
	useMemo,
	useState,
} from "react";
import { useNavigate } from "react-router-dom";
import { makeRequest } from "./backend";

interface IAuthContext {
	isAuthenticated: boolean;
	isCheckingAuth: boolean;
	jwt: string | null;
	login: (jwt: string) => void;
	logout: () => void;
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

	const login = (newJwt: string) => {
		localStorage.setItem("jwt", newJwt);
		setJwt(newJwt);
		setIsAuthenticated(true);
		setIsCheckingAuth(false);
	};

	const logout = () => {
		localStorage.removeItem("jwt");
		setJwt(null);
		setIsAuthenticated(false);
		setIsCheckingAuth(false);
		navigate('/');
	};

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
		[isAuthenticated, isCheckingAuth, jwt],
	);

	return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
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
