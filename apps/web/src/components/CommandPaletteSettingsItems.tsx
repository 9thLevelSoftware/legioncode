import { useLocation, useNavigate } from "@tanstack/react-router";
import { decodeMsg, useGT, useMessages } from "gt-react";
import { SettingsIcon } from "lucide-react";

import type { CommandPaletteActionItem } from "./CommandPalette.logic";
import { ITEM_ICON_CLASS } from "./CommandPalette.logic";
import { settingsForThisPlatform, SETTINGS_SECTION_LABELS } from "./settings/settingsSearch";
import { useAvailableSettingsSearchItems } from "./settings/useAvailableSettingsSearchItems";

/**
 * Every setting as a palette item. A hook of its own so the compiler can cache the list:
 * inline in the dialog, each keystroke translated every setting's search terms again.
 */
export function useCommandPaletteSettingsItems(): ReadonlyArray<CommandPaletteActionItem> {
  const gt = useGT();
  const messages = useMessages();
  const navigate = useNavigate();
  const pathname = useLocation({ select: (location) => location.pathname });
  const available = useAvailableSettingsSearchItems();
  return settingsForThisPlatform(available).map((item) => ({
    kind: "action",
    value: `setting:${item.id}`,
    // Matches the English and the displayed language, like the settings search.
    searchTerms: [
      item.title,
      SETTINGS_SECTION_LABELS[item.to],
      ...(item.searchTerms ?? []),
    ].flatMap((term) => [messages(term), decodeMsg(term)]),
    title: messages(item.title),
    description: gt("Settings · {section}", {
      section: messages(SETTINGS_SECTION_LABELS[item.to]),
    }),
    ...(item.secondary ? { secondary: true } : {}),
    icon: <SettingsIcon className={ITEM_ICON_CLASS} />,
    run: async () => {
      await navigate({
        to: item.to,
        hash: item.targetId ?? item.id,
        replace: pathname === item.to,
        hashScrollIntoView: false,
      });
    },
  }));
}
