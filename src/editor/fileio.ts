// .jpwabc encoding helpers. JP-Word writes UTF-16LE; we read BOM-aware and
// write UTF-16LE with a BOM for unambiguous round-tripping.

import { isTauri } from "@tauri-apps/api/core";

// 编解码挪到无依赖的 common/jpwcodec.ts（Node 端也用），这里照旧导出
export { decodeJpwabc, encodeJpwabc } from "../common/jpwcodec";

/** 路径在别的应用的数据目录里（macOS 的 `~/Library/Containers`、`~/Library/Group Containers`，比如从微信收的文件）。
 *  macOS 的「App 数据」保护：不经用户在选文件框里点选就去读这些目录，系统会弹「想访问其他 App 的数据」；
 *  桌面版是临时签名（ad-hoc），每次构建签名都变，点了允许也记不住，所以凡是没经用户点选的访问（开机重开上次文件、
 *  顺着谱所在目录找样式表）一律避开这些目录。用户自己在选文件框里选的文件照常读，系统不问。 */
export function isOtherAppData(path: string): boolean {
  return /\/Library\/(Group )?Containers\//.test(path);
}

export function isTauriRuntime(): boolean {
  try {
    return isTauri();
  } catch {
    return false;
  }
}

/** 落盘：Tauri 走保存对话框 + writeFile，浏览器走 a[download]。
 *  返回落盘路径（仅 Tauri；用户取消或浏览器下载返回 null）。 */
export async function saveBytes(
  bytes: Uint8Array,
  defaultName: string,
  mime = "application/octet-stream",
): Promise<string | null> {
  if (isTauriRuntime()) {
    const { save } = await import("@tauri-apps/plugin-dialog");
    const dest = await save({ defaultPath: defaultName });
    if (!dest) return null;
    const { writeFile } = await import("@tauri-apps/plugin-fs");
    await writeFile(dest, bytes);
    return dest;
  } else {
    const ab = new ArrayBuffer(bytes.byteLength);
    new Uint8Array(ab).set(bytes);
    const blob = new Blob([ab], { type: mime });
    const a = document.createElement("a");
    const url = URL.createObjectURL(blob);
    a.href = url;
    a.download = defaultName;
    a.style.display = "none";
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    return null;
  }
}

