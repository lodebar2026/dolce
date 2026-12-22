// 导出板块：按用途分组，点一项就导出。清单在 `editor/export.ts::exportGroups`。
import { useSignal } from "@preact/signals";
import { FileMusic, Headphones, Presentation, Printer, Share2, type LucideIcon } from "lucide-preact";
import type { App } from "../../editor/app";
import type { ExportUse } from "../../editor/scorekind";
import { exportGroups, type ExportItem } from "../../editor/export";
import { t } from "../lang";
import { Fold } from "../kit/controls";

const ICON: Record<ExportUse, LucideIcon> = { print: Printer, slides: Presentation, listen: Headphones, apps: Share2, save: FileMusic };

export function ExportPage({ app }: { app: App }) {
  void app.revision.value;
  const busy = useSignal<string | null>(null);
  const failed = useSignal<{ id: string; error: string } | null>(null);
  const run = async (it: ExportItem): Promise<void> => {
    if (busy.peek()) return;
    busy.value = it.id;
    failed.value = null;
    try {
      await it.run(app);
    } catch (e) {
      console.error(e);
      failed.value = { id: it.id, error: e instanceof Error ? e.message : String(e) };
    } finally {
      busy.value = null;
    }
  };
  const item = (it: ExportItem) => (
    <div key={it.id}>
      <button id={`export-${it.id}`} type="button" class="sh-export-item" disabled={busy.value !== null} onClick={() => void run(it)}>
        <strong>{it.label}</strong>
        {busy.value === it.id ? <small>{t("export.busy")}</small> : it.note && <small>{it.note}</small>}
      </button>
      {failed.value?.id === it.id && <p class="k-error" role="alert">{`${t("export.failed")}：${failed.value.error}`}</p>}
    </div>
  );
  return (
    <div class="sh-export">
      <h1>{t("export.title")}</h1>
      <p class="k-hint">{t("export.lead")}</p>
      <div class="sh-export-groups">
        {exportGroups(app).map((g) => {
          const Icon = ICON[g.id];
          return (
            <section key={g.id} class={`sh-export-group g-${g.id}`}>
              <h2><Icon size={18} aria-hidden="true" />{t(`export.${g.id}`)}</h2>
              {g.items.map(item)}
              {!!g.more?.length && <Fold title={t("export.more")}>{g.more.map(item)}</Fold>}
            </section>
          );
        })}
      </div>
    </div>
  );
}
