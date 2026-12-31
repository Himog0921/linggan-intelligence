import type { InferenceSession, Tensor } from 'onnxruntime-web';

// Keep V13's case-sensitive WordPiece + CLS pooling and 512-D quantization.
export function tokenize(text: string, vocab: Map<string, number>) {
  const ids = [101];
  for (const term of text.match(/[\p{Script=Han}\p{P}]|[^\p{Script=Han}\p{P}\s\p{C}]+/gu) ?? []) {
    const parts: number[] = [];
    for (let start = 0; start < term.length;) {
      let end = term.length;
      let id: number | undefined;
      while (end > start) {
        id = vocab.get((start ? '##' : '') + term.slice(start, end));
        if (id !== undefined) break;
        end--;
      }
      if (id === undefined) { parts.splice(0, parts.length, 100); break; }
      parts.push(id);
      start = end;
    }
    ids.push(...parts);
    if (ids.length >= 149) break;
  }
  return ids.slice(0, 149).concat(102);
}

export function encoder(session: InferenceSession, TensorClass: typeof Tensor, tokens: string[]) {
  const vocab = new Map(tokens.map((t, i) => [t, i]));
  return async (texts: string[]) => {
    const rows = texts.map(text => tokenize(text, vocab));
    const width = Math.max(...rows.map(row => row.length));
    const inputs: Record<string, Tensor> = {};
    for (const name of session.inputNames) {
      const data = new BigInt64Array(rows.length * width);
      rows.forEach((row,i) => row.forEach((token,j) => {
        data[i*width+j] = name === 'input_ids' ? BigInt(token) : name === 'attention_mask' ? 1n : 0n;
      }));
      inputs[name] = new TensorClass('int64', data, [rows.length, width]);
    }
    const output = await session.run(inputs);
    const hidden = output.last_hidden_state ?? output[session.outputNames[0]!]!;
    if (!(hidden.data instanceof Float32Array) || hidden.dims.at(-1) !== 512) throw new Error('本地语义模型输出不匹配');
    const data = hidden.data;
    return rows.map((_,i) => {
      const start = i * 512 * (hidden.dims.length === 3 ? width : 1);
      const cls = data.subarray(start,start+512);
      const norm = Math.hypot(...cls);
      if (!norm || !Number.isFinite(norm)) throw new Error('向量无效');
      return Int8Array.from(cls, v => Math.max(-127, Math.min(127, Math.round(550*v/norm))));
    });
  };
}

export function cosine(a: Int8Array, b: Int8Array) {
  let xy = 0, xx = 0, yy = 0;
  for (let i=0;i<a.length;i++) {
    const x=a[i]!, y=b[i]!;
    xy+=x*y;
    xx+=x*x;
    yy+=y*y;
  }
  return xy / Math.sqrt(xx * yy);
}
