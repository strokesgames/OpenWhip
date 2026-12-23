const { contextBridge, ipcRenderer } = require('electron');

const on = channel => fn => ipcRenderer.on(channel, (_event, data) => fn(data));

contextBridge.exposeInMainWorld('bridge', {
  whipCrack: () => ipcRenderer.send('whip-crack'),
  hideOverlay: () => ipcRenderer.send('hide-overlay'),
  onSpawnWhip: on('spawn-whip'),
  onDropWhip: on('drop-whip'),
  onHit: on('hit'),
  onStatus: on('status'),
});
