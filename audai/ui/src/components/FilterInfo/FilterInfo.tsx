import React from 'react';
import { FilterInfo as FilterInfoType } from '../../types';
import styles from './FilterInfo.module.css';

interface FilterInfoProps {
  filters: FilterInfoType[];
}

export const FilterInfo: React.FC<FilterInfoProps> = ({ filters }) => {
  if (filters.length === 0) {
    return <div className={styles.emptyState}>No filter chain</div>;
  }

  const sortedFilters = [...filters].sort((a, b) => a.freq - b.freq);

  return (
    <div className={styles.container}>
      <div className={styles.label}>Best Chain:</div>
      <table className={styles.table}>
        <thead>
          <tr>
            <th className={styles.headerCellEmpty}></th>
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
