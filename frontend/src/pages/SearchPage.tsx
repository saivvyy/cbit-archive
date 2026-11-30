import CourseSearchForm from "../components/Search/SearchForm";
import StatsShowcase from "../components/Search/Stats";

function SearchPage() {
  return (
    <div className="search-view">
      <div className="search-view-header">
        <h1 className="search-title">The Examination Archive</h1>
        <p className="search-desc">
          Browse and study past mid-semester and semester-end question papers across every department and academic regulation at CBIT.
        </p>
        <StatsShowcase />
      </div>

      <CourseSearchForm />
    </div>
  );
}

export default SearchPage;
