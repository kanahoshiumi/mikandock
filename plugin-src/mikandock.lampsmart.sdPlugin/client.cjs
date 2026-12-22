module.exports = function connect(handler, closed) {
  const [, , , port, , uuid, , event] = process.argv;
  const ws = new WebSocket("ws://127.0.0.1:" + port);
  ws.onopen = () => ws.send(JSON.stringify({ uuid, event }));
  ws.onmessage = (e) => {
    const msg = JSON.parse(e.data);
    handler(msg, (event, payload = {}) => {
      if (ws.readyState === 1)
        ws.send(JSON.stringify({ event, context: msg.context, payload }));
    });
  };
  ws.onclose = () => {
    closed?.();
    process.exit(0);
  };
};
