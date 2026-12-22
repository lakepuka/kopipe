import { describe, expect, it } from "vitest";

import { previewDoc } from "./previewDoc";

describe("previewDoc", () => {
  it("外部読み込みを禁じる CSP を、本文より前に置く", () => {
    const out = previewDoc('<img src="https://example.com/pixel.png"><b>Tokyo</b>');
    expect(out).toContain("default-src 'none'");
    expect(out.indexOf("Content-Security-Policy")).toBeLessThan(out.indexOf("<img"));
    expect(out).toContain("<b>Tokyo</b>"); // 見た目の内容は残す
  });

  it("CSP で止められない link / meta / base を取り除く", () => {
    const out = previewDoc(
      '<head><link rel="preconnect" href="https://a.example"><base href="https://b.example/">' +
        '<meta http-equiv="refresh" content="0;url=https://c.example"></head>' +
        '<body><p>x</p><link rel="dns-prefetch" href="https://d.example"></body>',
    );
    expect(out).not.toMatch(/[abcd]\.example/);
    expect(out).toContain("<p>x</p>");
  });

  it("事前接続の起きる入れ子の枠とリンク先を外し、リンクの文字は残す", () => {
    const out = previewDoc(
      '<iframe src="https://a.example"></iframe><object data="https://b.example"></object>' +
        '<a href="https://c.example">link</a>' +
        '<svg><a xlink:href="https://d.example"><text>svg</text></a></svg>',
    );
    expect(out).not.toMatch(/[abcd]\.example/);
    expect(out).toContain("<a>link</a>");
  });

  it("埋め込みの style は残す", () => {
    const out = previewDoc('<style>p{color:red}</style><p style="margin:0">x</p>');
    expect(out).toContain("p{color:red}");
    expect(out).toContain('style="margin:0"');
  });
});
