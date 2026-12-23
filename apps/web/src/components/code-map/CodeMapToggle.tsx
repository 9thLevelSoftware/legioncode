import { useAtomValue } from "@effect/atom-react";
import { T, useGT } from "gt-react";
import { NetworkIcon } from "lucide-react";

import { shortcutLabelForCommand } from "~/keybindings";
import { primaryServerKeybindingsAtom } from "~/state/server";
import { Toggle } from "../ui/toggle";
import { Tooltip, TooltipPopup, TooltipTrigger } from "../ui/tooltip";
import { useCodeMapLayoutStore } from "./codeMapLayout";

export function CodeMapToggle(props: { readonly shown: boolean }) {
  const gt = useGT();
  const toggle = useCodeMapLayoutStore((state) => state.toggle);
  const keybindings = useAtomValue(primaryServerKeybindingsAtom);
  const shortcut = shortcutLabelForCommand(keybindings, "codeMap.toggle");
  const label = props.shown ? gt("Hide code map") : gt("Show code map");
  const labelWithShortcut = props.shown
    ? gt("Hide code map ({shortcut})", { shortcut })
    : gt("Show code map ({shortcut})", { shortcut });
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Toggle
            variant="outline"
            size="sm"
            pressed={props.shown}
            onPressedChange={toggle}
            data-code-map-toggle
          />
        }
      >
        <NetworkIcon className="size-3.5" />
        <T context="Button that shows or hides the code map">Map</T>
      </TooltipTrigger>
      <TooltipPopup side="bottom">{shortcut ? labelWithShortcut : label}</TooltipPopup>
    </Tooltip>
  );
}
