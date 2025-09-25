export interface PluginMessage {
  type: 'param_change' | 'set_size' | 'stf_data';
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

export interface PluginAction {
  type: 'Init' | 'SetSize' | 'SetGain';
}

export interface SetSizeAction extends PluginAction {
  type: 'SetSize';
  width: number;
  height: number;
}

export interface SetGainAction extends PluginAction {
  type: 'SetGain';
  value: number;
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
