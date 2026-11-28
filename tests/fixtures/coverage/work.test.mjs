import assert from 'node:assert/strict';
import test from 'node:test';
import { select } from './src/work.ts';

test('happy path', () => assert.equal(select(true), 4));
