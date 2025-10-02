export interface PluginMessage {
  type:
    | 'param_change'
    | 'set_size'
    | 'stf_data'
    | 'bypass_state'
    | 'pause_state'
    | 'best_chain';
}

export interface ParamChangeMessage extends PluginMessage {
  type: 'param_change';
  param: string;
  value: number;
  text: string;
}

export interface SetSizeMessage extends PluginMessage {
  type: 'set_size';
  width: number;
  height: number;
}

export interface StfDataMessage extends PluginMessage {
  type: 'stf_data';
  points: [number, number][];
}

export interface BypassStateMessage extends PluginMessage {
  type: 'bypass_state';
  bypassed: boolean;
}

export interface PauseStateMessage extends PluginMessage {
  type: 'pause_state';
  paused: boolean;
}

export interface FilterInfo {
  freq: number;
  gain: number;
  q: number;
  type: string;
}

export interface BestChainMessage extends PluginMessage {
  type: 'best_chain';
  points: [number, number][];
  diff: [number, number][];
  score: number;
  filters: FilterInfo[];
}

export interface PluginAction {
  type: 'Init' | 'SetSize' | 'SetBypass' | 'SetPause';
}

export interface SetSizeAction extends PluginAction {
  type: 'SetSize';
  width: number;
  height: number;
}

export interface SetBypassAction extends PluginAction {
  type: 'SetBypass';
  bypassed: boolean;
}

export interface SetPauseAction extends PluginAction {
  type: 'SetPause';
  paused: boolean;
}

declare global {
  interface Window {
    onPluginMessage?: (msg: PluginMessage) => void;
    sendToPlugin?: (action: PluginAction) => void;
  }
}

// Function to send messages to the plugin
export function sendToPlugin(action: PluginAction): void {
  // The nih_plug_webview framework provides this function
  if (typeof window !== 'undefined' && window.sendToPlugin) {
    window.sendToPlugin(action);
  } else {
    // Fallback for development
    console.log('Sending to plugin:', action);
  }
}
