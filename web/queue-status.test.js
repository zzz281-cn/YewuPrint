import test from 'node:test';
import assert from 'node:assert/strict';
import {queueStatus} from './queue-status.js';

test('maintenance separates disconnected USB and unverified WSD queues by port',()=>{
  assert.equal(queueStatus({port:'USB002',offline:true,reason:'USB 未连接'}).other,true);
  assert.equal(queueStatus({port:'USB002',offline:false}).other,false);
  assert.equal(queueStatus({port:'WSD-123',offline:false}).other,true);
  assert.equal(queueStatus({port:'192.0.2.1:L3250',offline:false}).label,'队列可用');
  assert.equal(queueStatus(null).other,true);
});

import {connectedView} from './queue-status.js';

test('only confirmed installed queues enter the workbench and shared list',()=>{
  const info={queues:['USB','old','WSD','LAN','missing'].map(name=>({name})),shared:['USB','old','WSD']};
  const devices=['online','offline','unconfirmed','online'].map((state,i)=>({state,queue:info.queues[i].name}));
  const view=connectedView(info,[...devices,{state:'online',queue:'uninstalled'}]);
  assert.deepEqual(view.queues.map(q=>q.name),['USB','LAN']);
  assert.deepEqual(view.shared,['USB']);
  assert.equal(view.installed.length,5);
  assert.equal(info.shared.length,3);
  assert.deepEqual(connectedView(info,[]).queues,[]);
});
