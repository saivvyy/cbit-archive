import { useCallback, useEffect, useState } from "react";
import { makeRequest } from "../../utils/backend";
import { subscribeArchiveStats } from "../../utils/statsSync";
import "./stats.scss";

function StatsShowcase() {
  const [stats, setStats] = useState<{
    total_papers: number;
    total_courses: number;
  } | null>(null);

  const fetchStats = useCallback(async () => {
    const response = await makeRequest("stats", "get");
    if (response.status === "success") {
      setStats(response.data);
    } else {
      console.error("Error loading stats:", response.message);
    }
  }, []);

  useEffect(() => {
    fetchStats();
    const unsubscribe = subscribeArchiveStats(fetchStats);
    return () => unsubscribe();
  }, [fetchStats]);

  const fmt = (num: number) => num.toLocaleString();

  return (
    <div className="stats-inline">
      {stats ? (
        <span>
          Serving <strong>{fmt(stats.total_papers)}</strong> question papers across <strong>{fmt(stats.total_courses)}</strong> courses
        </span>
      ) : (
        <span>Loading repository catalogue...</span>
      )}
    </div>
  );
}

export default StatsShowcase;
