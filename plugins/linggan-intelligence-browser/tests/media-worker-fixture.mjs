function listenerSet() {
  const listeners = new Set();
  return {
    addListener(listener) { listeners.add(listener); },
    removeListener(listener) { listeners.delete(listener); },
    emit(...args) { for (const listener of [...listeners]) listener(...args); },
    size() { return listeners.size; },
  };
}

export function connectedRuntime() {
  const onConnect = listenerSet();
  const runtime = {
    lastError: null,
    onConnect,
    connect({ name }) {
      const clientMessage = listenerSet();
      const workerMessage = listenerSet();
      const clientDisconnect = listenerSet();
      const workerDisconnect = listenerSet();
      let disconnected = false;
      const disconnect = () => {
        if (disconnected) return;
        disconnected = true;
        clientDisconnect.emit();
        workerDisconnect.emit();
      };
      const client = {
        name,
        onMessage: clientMessage,
        onDisconnect: clientDisconnect,
        postMessage(message) { queueMicrotask(() => workerMessage.emit(message)); },
        disconnect,
      };
      const worker = {
        name,
        onMessage: workerMessage,
        onDisconnect: workerDisconnect,
        postMessage(message) { queueMicrotask(() => clientMessage.emit(message)); },
        disconnect,
      };
      onConnect.emit(worker);
      return client;
    },
  };
  return runtime;
}
