import { useState, type DragEvent } from "react"
import { moveFleetId, reorderFleetIds } from "../utils/fleetPresentation"

export interface CardReorderOptions {
  /** 全量有序 ID 列表（用于持久化新顺序，保留当前筛选外的节点） */
  allIds: readonly string[]
  /** 提交新顺序的回调 */
  onCommit: (nextIds: string[]) => void
  /** 是否启用排序交互（默认 true） */
  enabled?: boolean
  /** 为 true 时整卡可拖拽（如节点总览布局模式）；为 false 时仅手柄可拖拽，避免误触卡内文本选中 */
  wholeCardDrag?: boolean
  /** 自定义拖拽落点重排逻辑（例如按服务商分组时跨组整块移动） */
  resolveDrop?: (allIds: readonly string[], fromId: string, toId: string) => string[]
  /** 自定义步进移动逻辑 */
  resolveMove?: (allIds: readonly string[], id: string, delta: -1 | 1, visibleIds?: readonly string[]) => string[]
}

export interface CardReorderItem {
  canMovePrev: boolean
  canMoveNext: boolean
  dragging: boolean
  dropTarget: boolean
  movePrev: () => void
  moveNext: () => void
  cardProps: {
    "data-reorder-card": ""
    "data-dragging"?: "true"
    "data-drop-target"?: "true"
    draggable?: boolean
    onDragStart?: (event: DragEvent<HTMLElement>) => void
    onDragOver?: (event: DragEvent<HTMLElement>) => void
    onDragLeave?: (event: DragEvent<HTMLElement>) => void
    onDrop?: (event: DragEvent<HTMLElement>) => void
    onDragEnd?: () => void
  }
  handleDragStart: (event: DragEvent<HTMLElement>) => void
  handleDragEnd: () => void
}

function sameOrder(a: readonly string[], b: readonly string[]) {
  return a.length === b.length && a.every((item, index) => item === b[index])
}

export function useCardReorder({
  allIds,
  onCommit,
  enabled = true,
  wholeCardDrag = false,
  resolveDrop,
  resolveMove,
}: CardReorderOptions) {
  const [dragId, setDragId] = useState<string | null>(null)
  const [dropId, setDropId] = useState<string | null>(null)

  function clearDrag() {
    setDragId(null)
    setDropId(null)
  }

  function commitIfChanged(next: string[]) {
    if (!sameOrder(allIds, next)) onCommit(next)
  }

  function startDrag(id: string, event: DragEvent<HTMLElement>, fromHandle: boolean) {
    if (!enabled) return
    setDragId(id)
    event.dataTransfer.effectAllowed = "move"
    event.dataTransfer.setData("text/plain", id)
    if (fromHandle && typeof event.dataTransfer.setDragImage === "function") {
      const card = event.currentTarget.closest("[data-reorder-card]")
      if (card instanceof HTMLElement) {
        const rect = card.getBoundingClientRect()
        event.dataTransfer.setDragImage(
          card,
          Math.max(0, Math.round(event.clientX - rect.left)),
          Math.max(0, Math.round(event.clientY - rect.top)),
        )
      }
    }
  }

  function item(id: string, visibleIds?: readonly string[]): CardReorderItem {
    const scope = visibleIds?.length ? visibleIds : allIds
    const idx = scope.indexOf(id)
    const canMovePrev = enabled && idx > 0
    const canMoveNext = enabled && idx >= 0 && idx < scope.length - 1
    const move = (delta: -1 | 1) => {
      if (!enabled) return
      const next = resolveMove
        ? resolveMove(allIds, id, delta, visibleIds)
        : moveFleetId(allIds, id, delta, visibleIds)
      commitIfChanged(next)
    }

    const cardProps: CardReorderItem["cardProps"] = {
      "data-reorder-card": "",
      "data-dragging": dragId === id ? "true" : undefined,
      "data-drop-target": dropId === id && dragId !== null && dragId !== id ? "true" : undefined,
      ...(enabled && wholeCardDrag
        ? {
            draggable: true,
            onDragStart: (event: DragEvent<HTMLElement>) => startDrag(id, event, false),
            onDragEnd: clearDrag,
          }
        : {}),
      ...(enabled
        ? {
            onDragOver: (event: DragEvent<HTMLElement>) => {
              if (!dragId || dragId === id) return
              event.preventDefault()
              event.dataTransfer.dropEffect = "move"
              if (dropId !== id) setDropId(id)
            },
            onDragLeave: (event: DragEvent<HTMLElement>) => {
              if (dropId !== id) return
              const nextTarget = event.relatedTarget
              if (nextTarget instanceof Node && event.currentTarget.contains(nextTarget)) return
              setDropId(null)
            },
            onDrop: (event: DragEvent<HTMLElement>) => {
              const from = dragId || event.dataTransfer.getData("text/plain")
              if (!from || from === id || !allIds.includes(from)) {
                clearDrag()
                return
              }
              event.preventDefault()
              const next = resolveDrop
                ? resolveDrop(allIds, from, id)
                : reorderFleetIds(allIds, from, id)
              commitIfChanged(next)
              clearDrag()
            },
          }
        : {}),
    }

    return {
      canMovePrev,
      canMoveNext,
      dragging: dragId === id,
      dropTarget: dropId === id && dragId !== null && dragId !== id,
      movePrev: () => move(-1),
      moveNext: () => move(1),
      cardProps,
      handleDragStart: (event: DragEvent<HTMLElement>) => startDrag(id, event, true),
      handleDragEnd: clearDrag,
    }
  }

  return { dragId, dropId, item }
}
