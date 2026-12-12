import React from 'react';
import {Composition} from 'remotion';
import {Story, STORY_FRAMES, FPS, W, H, Props} from './Story';

// The footage description comes from video/prep.py (public/props.json, passed with --props).
export const Root: React.FC = () => (
	<Composition id="story" component={Story} durationInFrames={STORY_FRAMES} fps={FPS} width={W} height={H} defaultProps={{} as Props} />
);
