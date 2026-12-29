// Electron can finish closing all windows but stay alive waiting for native shutdown.
// Only terminate the isolated child we launched.
export async function closeReference(app) {
  const child = app.process();
  const timer = setTimeout(() => {
    if (child.exitCode === null && !child.signalCode) child.kill('SIGKILL');
  }, 3500);
  try {
    await app.close().catch(() => {});
  } finally {
    clearTimeout(timer);
  }
}
