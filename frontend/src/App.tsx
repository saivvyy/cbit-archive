import { BrowserRouter, Route, Routes } from "react-router-dom";
import SearchPage from "./pages/SearchPage";
import UploadPage from "./pages/UploadPage";
import OAuthPage from "./pages/OAuthPage";
import AdminLayout from "./pages/AdminLayout";
import AdminDashboard from "./pages/AdminDashboard";
import TrashPage from "./pages/TrashPage";
import { AuthProvider } from "./utils/auth";
import { ThemeProvider } from "./utils/theme";
import { Navbar, Footer } from "./components/Common/Common";
import { Toaster } from "react-hot-toast";

function App() {
  return (
    <ThemeProvider>
      <BrowserRouter>
        <AuthProvider>
          <div className="app-layout">
            <a href="#main-content" className="skip-to-content">
              Skip to content
            </a>
            <Navbar />
            <main id="main-content" className="app-main" tabIndex={-1}>
              <Routes>
                <Route
                  path="/"
                  element={<SearchPage />}
                />
                <Route
                  path="/upload"
                  element={<UploadPage />}
                />
                <Route
                  path="/oauth"
                  element={<OAuthPage />}
                />
                <Route path="/admin" element={<AdminLayout />}>
                  <Route
                    index
                    element={<AdminDashboard />}
                  />
                  <Route
                    path="trash"
                    element={<TrashPage />}
                  />
                </Route>
              </Routes>
            </main>
            <Footer />
          </div>
          <Toaster
            toastOptions={{
              position: 'bottom-center',
              className: 'toast'
            }}
          />
        </AuthProvider>
      </BrowserRouter>
    </ThemeProvider>
  );
}

export default App;
