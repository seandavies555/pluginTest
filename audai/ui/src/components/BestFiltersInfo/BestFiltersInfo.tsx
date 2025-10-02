import React from 'react';
import { FilterInfo } from '../../types';
import styles from './BestFiltersInfo.module.css';

interface BestFiltersInfoProps {
  filters: FilterInfo[];
  score: number | null;
}

export const BestFiltersInfo: React.FC<BestFiltersInfoProps> = ({
  filters,
  score,
}) => {
  if (filters.length === 0) {
    return <div className={styles.emptyState}></div>;
  }

  const sortedFilters = [...filters].sort((a, b) => a.freq - b.freq);

  return (
    <div className={styles.container}>
      <table className={styles.table}>
        <thead>
          <tr>
            <th className={styles.headerCellScore}>
              {score !== null ? `${score.toFixed(1)}dB` : ''}
            </th>
            {sortedFilters.map((_, index) => (
              <th key={index} className={styles.filterHeader}>
                Filter {index + 1}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          <tr>
            <td className={styles.rowLabel}>fc</td>
            {sortedFilters.map((filter, index) => (
              <td key={index} className={styles.dataCell}>
                {filter.freq.toFixed(0)}Hz
              </td>
            ))}
          </tr>
          <tr>
            <td className={styles.rowLabel}>Gain</td>
            {sortedFilters.map((filter, index) => (
              <td key={index} className={styles.dataCell}>
                {filter.gain.toFixed(1)}dB
              </td>
            ))}
          </tr>
          <tr>
            <td className={styles.rowLabel}>Q</td>
            {sortedFilters.map((filter, index) => (
              <td key={index} className={styles.dataCell}>
                {filter.q.toFixed(2)}
              </td>
            ))}
          </tr>
        </tbody>
      </table>
    </div>
  );
};
