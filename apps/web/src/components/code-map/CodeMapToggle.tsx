import { T, useGT } from "gt-react";
import { NetworkIcon } from "lucide-react";

import { Toggle } from "../ui/toggle";
import { Tooltip, TooltipPopup, TooltipTrigger } from "../ui/tooltip";
import { useCodeMapLayoutStore } from "./codeMapLayout";

export function CodeMapToggle(props: { readonly shown: boolean }) {
  const gt = useGT();
  const toggle = useCodeMapLayoutStore((state) => state.toggle);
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
      <TooltipPopup side="bottom">
        {props.shown ? gt("Hide code map") : gt("Show code map")}
      </TooltipPopup>
    </Tooltip>
  );
}
