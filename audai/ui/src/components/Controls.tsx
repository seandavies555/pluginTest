import React from 'react';
import { sendToPlugin, SetGainAction } from '../types';

interface ControlsProps {
  gainValue: number;
  gainText: string;
}

export const Controls: React.FC<ControlsProps> = ({ gainValue, gainText }) => {
  const handleGainChange = (event: React.ChangeEvent<HTMLInputElement>) => {
    const value = parseFloat(event.target.value);
    sendToPlugin({ type: 'SetGain', value } as SetGainAction);
  };

  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        marginBottom: '20px',
        background: '#3a3a3a',
        padding: '10px',
        borderRadius: '5px',
      }}
    >
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          marginRight: '20px',
        }}
      >
        <label
          style={{
            marginRight: '10px',
            fontSize: '14px',
          }}
        >
          Gain:
        </label>
        <input
          type="range"
          min="0"
          max="1"
          step="0.01"
          value={gainValue}
          onChange={handleGainChange}
          style={{
            width: '150px',
            marginRight: '10px',
          }}
        />
        <span
          style={{
            fontSize: '12px',
            color: '#ccc',
            minWidth: '60px',
          }}
        >
          {gainText}
        </span>
      </div>
    </div>
  );
};
