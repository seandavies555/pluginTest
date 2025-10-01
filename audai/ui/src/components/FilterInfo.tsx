import React from 'react';
import { FilterInfo as FilterInfoType } from '../types';

interface FilterInfoProps {
  filters: FilterInfoType[];
}

export const FilterInfo: React.FC<FilterInfoProps> = ({ filters }) => {
  if (filters.length === 0) {
    return (
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          color: '#666',
          fontSize: '12px',
          fontStyle: 'italic',
        }}
      >
        No filter chain
      </div>
    );
  }

  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        gap: '10px',
        flex: 1,
        overflowX: 'auto',
        overflowY: 'hidden',
      }}
    >
      <table
        style={{
          borderCollapse: 'collapse',
          fontSize: '11px',
          color: '#fff',
        }}
      >
        <thead>
          <tr>
            <th
              style={{
                padding: '4px 8px',
                textAlign: 'left',
                borderBottom: '1px solid #ff0000',
                color: '#ff0000',
                fontWeight: 'bold',
              }}
            ></th>
            {filters
              .sort((a, b) => a.freq - b.freq)
              .map((_, index) => (
                <th
                  key={index}
                  style={{
                    padding: '4px 8px',
                    textAlign: 'center',
                    borderBottom: '1px solid #ff0000',
                    color: '#ff8888',
                    fontWeight: 'bold',
                    whiteSpace: 'nowrap',
                  }}
                >
                  Filter {index + 1}
                </th>
              ))}
          </tr>
        </thead>
        <tbody>
          <tr>
            <td
              style={{
                padding: '4px 8px',
                color: '#aaa',
                fontWeight: 'bold',
              }}
            >
              fc
            </td>
            {filters.map((filter, index) => (
              <td
                key={index}
                style={{
                  padding: '4px 8px',
                  textAlign: 'center',
                  color: '#ddd',
                }}
              >
                {filter.freq.toFixed(0)}Hz
              </td>
            ))}
          </tr>
          <tr>
            <td
              style={{
                padding: '4px 8px',
                color: '#aaa',
                fontWeight: 'bold',
              }}
            >
              Gain
            </td>
            {filters.map((filter, index) => (
              <td
                key={index}
                style={{
                  padding: '4px 8px',
                  textAlign: 'center',
                  color: '#ddd',
                }}
              >
                {filter.gain.toFixed(1)}dB
              </td>
            ))}
          </tr>
          <tr>
            <td
              style={{
                padding: '4px 8px',
                color: '#aaa',
                fontWeight: 'bold',
              }}
            >
              Q
            </td>
            {filters.map((filter, index) => (
              <td
                key={index}
                style={{
                  padding: '4px 8px',
                  textAlign: 'center',
                  color: '#ddd',
                }}
              >
                {filter.q.toFixed(2)}
              </td>
            ))}
          </tr>
        </tbody>
      </table>
    </div>
  );
};
