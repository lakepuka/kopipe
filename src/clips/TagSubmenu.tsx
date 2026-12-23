import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { useT } from "../i18n";

// 閉じるまでの猶予。親項目から斜めに移動して一瞬外れただけで閉じると、狙った項目に届かない。
const CLOSE_DELAY_MS = 180;

const sameTag = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

// コンテキストメニューの「タグを追加」。ホバーで横にタグ一覧を開き、クリックで付け外しする。
// 続けて複数を切り替えられるよう、押してもメニューは閉じない。
export function TagSubmenu({
  tags,
  allTags,
  onChange,
  onNew,
}: {
  tags: string[];
  allTags: string[];
  onChange: (next: string[]) => void;
  onNew: () => void;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  // 並びはメニューを開いた時点で固定する。最後の 1 件から外したタグは一覧（allTags）から
  // 消えるため、そのまま追従すると押した項目が消えて元に戻せない。
  const [names] = useState(() => [
    ...allTags,
    ...tags.filter((name) => !allTags.some((n) => sameTag(n, name))),
  ]);
  const wrapRef = useRef<HTMLDivElement>(null);
  const flyRef = useRef<HTMLDivElement>(null);
  const timer = useRef<number | undefined>(undefined);
  const [pos, setPos] = useState({ left: 0, top: 0 });

  useEffect(() => () => window.clearTimeout(timer.current), []);

  // 右に開き、収まらなければ左、どちらも無理なら画面内に収める。縦もはみ出す分だけ上げる。
  useLayoutEffect(() => {
    if (!open || !wrapRef.current || !flyRef.current) return;
    const M = 4;
    const wrap = wrapRef.current.getBoundingClientRect();
    const fly = flyRef.current.getBoundingClientRect();
    const maxLeft = window.innerWidth - fly.width - M;
    let left = wrap.right;
    if (left > maxLeft) left = wrap.left - fly.width >= M ? wrap.left - fly.width : maxLeft;
    const top = Math.min(wrap.top - 5, window.innerHeight - fly.height - M);
    setPos({ left: Math.max(M, left) - wrap.left, top: Math.max(M, top) - wrap.top });
  }, [open]);

  function show() {
    window.clearTimeout(timer.current);
    setOpen(true);
  }

  function hideSoon() {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setOpen(false), CLOSE_DELAY_MS);
  }

  function toggle(name: string) {
    onChange(
      tags.some((n) => sameTag(n, name)) ? tags.filter((n) => !sameTag(n, name)) : [...tags, name],
    );
  }

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: ホバーは補助で、中のボタンはキーボードでも操作できる。
    <div ref={wrapRef} className="submenu" onMouseEnter={show} onMouseLeave={hideSoon}>
      <button
        type="button"
        className={`submenu-trigger${open ? " open" : ""}`}
        aria-haspopup="true"
        aria-expanded={open}
        onClick={show}
      >
        <span>{t("tag_add")}</span>
        <svg
          viewBox="0 0 16 16"
          width="11"
          height="11"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.6"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
        >
          <path d="M6 3.5l4.5 4.5L6 12.5" />
        </svg>
      </button>
      {open && (
        <div ref={flyRef} className="context-menu tag-flyout" style={pos}>
          {names.length > 0 && (
            <>
              <div className="tag-flyout-list">
                {names.map((name) => {
                  const on = tags.some((n) => sameTag(n, name));
                  return (
                    <button
                      key={name}
                      type="button"
                      className={`tag-toggle${on ? " on" : ""}`}
                      aria-pressed={on}
                      title={name}
                      onClick={() => toggle(name)}
                    >
                      {/* 印の幅は OFF でも確保し、切り替えで文字が動かないようにする。 */}
                      <svg
                        viewBox="0 0 16 16"
                        width="12"
                        height="12"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="2"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        aria-hidden="true"
                      >
                        <path d="M3 8.5l3.5 3.5L13 4.5" />
                      </svg>
                      <span>{name}</span>
                    </button>
                  );
                })}
              </div>
              <div className="menu-sep" />
            </>
          )}
          <button type="button" className="tag-new" onClick={onNew}>
            {t("tag_new")}
          </button>
        </div>
      )}
    </div>
  );
}
