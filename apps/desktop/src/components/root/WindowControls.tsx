import { Close, CropSquare, FilterNone, Remove } from "@mui/icons-material";
import { Box, IconButton, type SxProps, type Theme } from "@mui/material";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { isLinux, isMacOS } from "../../utils/env.utils";

type ResizeDirection =
  | "East"
  | "North"
  | "NorthEast"
  | "NorthWest"
  | "South"
  | "SouthEast"
  | "SouthWest"
  | "West";

export const shouldShowCustomWindowControls = () => !isMacOS();

export const dragRegionProps = { "data-tauri-drag-region": true } as const;

export const handleTitleBarDoubleClick = (event: React.MouseEvent) => {
  if (isMacOS()) {
    return;
  }

  const target = event.target as HTMLElement;
  if (!target.hasAttribute("data-tauri-drag-region")) {
    return;
  }

  void getCurrentWindow().toggleMaximize();
};

export const WindowControls = () => {
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    if (!shouldShowCustomWindowControls()) {
      return;
    }

    const win = getCurrentWindow();
    let cancelled = false;
    let unlisten: (() => void) | undefined;

    void win.isMaximized().then((maximized) => {
      if (!cancelled) {
        setIsMaximized(maximized);
      }
    });
    void win
      .onResized(() => {
        void win.isMaximized().then((maximized) => {
          if (!cancelled) {
            setIsMaximized(maximized);
          }
        });
      })
      .then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      });

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  if (!shouldShowCustomWindowControls()) {
    return null;
  }

  const win = getCurrentWindow();

  return (
    <Box sx={{ display: "flex", alignItems: "center", ml: 1 }}>
      <IconButton
        size="small"
        onClick={() => void win.minimize()}
        sx={{ width: 34, height: 34, borderRadius: 8 }}
      >
        <Remove fontSize="small" />
      </IconButton>
      <IconButton
        size="small"
        onClick={() => void win.toggleMaximize()}
        sx={{ width: 34, height: 34, borderRadius: 8 }}
      >
        {isMaximized ? (
          <FilterNone sx={{ fontSize: 15 }} />
        ) : (
          <CropSquare sx={{ fontSize: 15 }} />
        )}
      </IconButton>
      <IconButton
        size="small"
        onClick={() => void win.close()}
        sx={{
          width: 34,
          height: 34,
          borderRadius: 8,
          "&:hover": {
            backgroundColor: "error.main",
            color: "common.white",
          },
        }}
      >
        <Close fontSize="small" />
      </IconButton>
    </Box>
  );
};

const resizeHandles: { direction: ResizeDirection; sx: SxProps<Theme> }[] = [
  {
    direction: "North",
    sx: { top: 0, left: 8, right: 8, height: 5, cursor: "ns-resize" },
  },
  {
    direction: "South",
    sx: { bottom: 0, left: 8, right: 8, height: 5, cursor: "ns-resize" },
  },
  {
    direction: "West",
    sx: { left: 0, top: 8, bottom: 8, width: 5, cursor: "ew-resize" },
  },
  {
    direction: "East",
    sx: { right: 0, top: 8, bottom: 8, width: 5, cursor: "ew-resize" },
  },
  {
    direction: "NorthWest",
    sx: { top: 0, left: 0, width: 8, height: 8, cursor: "nwse-resize" },
  },
  {
    direction: "NorthEast",
    sx: { top: 0, right: 0, width: 8, height: 8, cursor: "nesw-resize" },
  },
  {
    direction: "SouthWest",
    sx: { bottom: 0, left: 0, width: 8, height: 8, cursor: "nesw-resize" },
  },
  {
    direction: "SouthEast",
    sx: { bottom: 0, right: 0, width: 8, height: 8, cursor: "nwse-resize" },
  },
];

export const WindowResizeEdges = () => {
  if (isMacOS() || !isLinux()) {
    return null;
  }

  const win = getCurrentWindow();

  return (
    <>
      {resizeHandles.map(({ direction, sx }) => (
        <Box
          key={direction}
          onMouseDown={(event) => {
            event.preventDefault();
            void win.startResizeDragging(direction);
          }}
          sx={{
            position: "fixed",
            zIndex: 9999,
            ...sx,
          }}
        />
      ))}
    </>
  );
};
