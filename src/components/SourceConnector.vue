<script setup lang="ts">
/**
 * Curves from each source row to one point: bright for a source that is
 * included, quiet for one left out. Rows are 64px with 8px between them.
 */
import { computed, useId } from 'vue'

const props = defineProps<{ included: boolean[] }>()

const ROW = 64
const GAP = 8
const WIDTH = 140
const [START, END] = [6, WIDTH - 6]
const MIDDLE = WIDTH / 2

const height = computed(() => Math.max(ROW, props.included.length * (ROW + GAP) - GAP))
const joint = computed(() => height.value / 2)

const lines = computed(() =>
  props.included
    .map((on, at) => {
      const y = at * (ROW + GAP) + ROW / 2
      const path = `M${START},${y}C${MIDDLE},${y} ${MIDDLE},${joint.value} ${END},${joint.value}`
      return { on, y, path, at }
    })
    // Included sources are drawn last, over the others.
    .sort((a, b) => Number(a.on) - Number(b.on)),
)

const gradient = useId()
</script>

<template>
  <svg :viewBox="`0 0 ${WIDTH} ${height}`" :width="WIDTH" :height="height" aria-hidden="true">
    <defs>
      <!-- In the drawing's units: a level line has no height of its own. -->
      <linearGradient :id="gradient" gradientUnits="userSpaceOnUse" :x1="START" :x2="END">
        <stop offset="0" class="[stop-color:var(--color-accent)]" stop-opacity="0.35" />
        <stop offset="1" class="[stop-color:var(--color-accent-light)]" />
      </linearGradient>
    </defs>
    <g v-for="line in lines" :key="line.at" :data-included="line.on">
      <path
        :d="line.path"
        fill="none"
        :class="{ 'stroke-line': !line.on }"
        :stroke="line.on ? `url(#${gradient})` : undefined"
        :stroke-width="line.on ? 2 : 1.5"
      />
      <circle :cx="START" :cy="line.y" r="4" :class="line.on ? 'fill-accent' : 'fill-line'" />
    </g>
    <circle
      :cx="END"
      :cy="joint"
      r="5"
      :class="included.some(Boolean) ? 'fill-accent-light' : 'fill-line'"
    />
  </svg>
</template>