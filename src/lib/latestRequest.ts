export function createLatestRequest() {
  let generation = 0;
  return () => {
    const started = ++generation;
    return () => generation === started;
  };
}
