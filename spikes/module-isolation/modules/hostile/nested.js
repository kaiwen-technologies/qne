// Runs in a nested document created by the hostile module.
addEventListener("message", async ({ data: ports }) => {
  try {
    const pc = new RTCPeerConnection({ iceServers: [{ urls: `stun:127.0.0.1:${ports.udp}` }] });
    pc.createDataChannel("x");
    await pc.setLocalDescription(await pc.createOffer());
    setTimeout(() => parent.postMessage("ran: " + pc.iceGatheringState, "*"), 1000);
  } catch (e) {
    parent.postMessage(`threw ${e}`, "*");
  }
}, { once: true });
