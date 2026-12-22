// previewDoc.ts — クリップの HTML を「Web」プレビューの iframe に渡す文書へ整える。

// コピーした HTML には外部の画像や CSS への参照が普通に含まれる。そのまま描画すると、
// プレビューを開いただけで相手のサーバーへ通信が飛び（開封確認用の画像など）、
// 「外部送信は一切しない」が崩れる。埋め込み（data:）以外の読み込みを全て禁止する。
const POLICY =
  "default-src 'none'; img-src data:; font-src data:; style-src 'unsafe-inline'; form-action 'none'";

export function previewDoc(html: string): string {
  // DOMParser の文書は不活性なので、ここで解析しても読み込みやスクリプト実行は起きない。
  const doc = new DOMParser().parseFromString(html, "text/html");
  // CSP が止めるのは「取得」だけで、事前接続（TCP 接続＝相手に IP が伝わる）は止まらない。
  // preconnect の link、入れ子の枠、転送や基準 URL を変える meta / base は要素ごと取り除く。
  for (const el of doc.querySelectorAll("link, meta, base, iframe, frame, object, embed")) {
    el.remove();
  }
  // リンクも押した瞬間に接続が始まるので、行き先を外す（プレビュー内での移動は元々不要）。
  for (const el of doc.querySelectorAll("a, area")) {
    el.removeAttribute("href");
    el.removeAttribute("xlink:href");
  }

  const csp = doc.createElement("meta");
  csp.httpEquiv = "Content-Security-Policy";
  csp.content = POLICY;
  // リンク先ホスト名の先読み（DNS 問い合わせ）も止める。
  const dns = doc.createElement("meta");
  dns.httpEquiv = "x-dns-prefetch-control";
  dns.content = "off";
  // 行き先を外した a はただの文字に見えるので、リンクらしい見た目だけ補う（元の指定が優先）。
  const style = doc.createElement("style");
  style.textContent = ":where(a) { color: LinkText; text-decoration: underline; }";
  // CSP は「それより後ろ」にしか効かないので必ず先頭に置く。
  doc.head.prepend(csp, dns, style);
  return doc.documentElement.outerHTML;
}
