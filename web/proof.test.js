import {test} from 'node:test';
import assert from 'node:assert/strict';
import {spreadOrder} from './proof.js';

test('booklet pairs outside and inside pages without changing the input',()=>{
  const pages=[1,2,3,4,5,6,7,8];
  assert.deepEqual(spreadOrder(pages,'book'),[[8,1],[2,7],[6,3],[4,5]]);
  assert.deepEqual(spreadOrder([1,2,3],'book'),[[null,1],[2,3]]);
  assert.deepEqual(spreadOrder(pages,'normal').flat(),pages);
});
test('splitting preserves reverse order and duplicates each selected page once',()=>{
  assert.deepEqual(spreadOrder([5,3,1],'split'),[[5],[5],[3],[3],[1],[1]]);
  assert.deepEqual(spreadOrder([3],'vertical'),[[3],[3]]);
});