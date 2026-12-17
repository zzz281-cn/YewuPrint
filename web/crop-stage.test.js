import test from 'node:test';
import assert from 'node:assert/strict';
import {moveBox,resizeBox} from './crop-stage.js';

const q=[[.25,.25],[.75,.25],[.75,.75],[.25,.75]];
test('crop moves without stretching and stops at the paper edge',()=>{
  assert.deepEqual(moveBox(q,2,-1),[[.5,0],[1,0],[1,.5],[.5,.5]]);
});
test('crop side handle preserves opposite edge and locked ratio',()=>{
  assert.deepEqual(resizeBox(q,'e',1,.5,1),[[.25,.125],[1,.125],[1,.875],[.25,.875]]);
  assert.equal(resizeBox(q,'nw',.8,.8,null),null);
});
test('crop corners keep the opposite point fixed',()=>{
  assert.deepEqual(resizeBox(q,'nw',0,.125,null),[[0,.125],[.75,.125],[.75,.75],[0,.75]]);
});