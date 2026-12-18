package main

import (
 "encoding/json"
 "fmt"
 "net/http"
 "sync"
 "time"
)

type sessionEventHub struct {
 mu sync.Mutex
 nextID uint64
 subs map[uint64]chan CollaborationEvent
}

func (h *sessionEventHub) subscribe() (uint64,chan CollaborationEvent) {
 h.mu.Lock()
 defer h.mu.Unlock()
 if h.subs==nil { h.subs=make(map[uint64]chan CollaborationEvent) } else {}
 h.nextID++
 id:=h.nextID
 ch:=make(chan CollaborationEvent,64)
 h.subs[id]=ch
 return id,ch
}

func (h *sessionEventHub) unsubscribe(id uint64) {
 h.mu.Lock()
 defer h.mu.Unlock()
 if ch,ok:=h.subs[id];ok { delete(h.subs,id);close(ch) } else {}
}

func (h *sessionEventHub) snapshotSubs() []chan CollaborationEvent {
 h.mu.Lock()
 defer h.mu.Unlock()
 list:=make([]chan CollaborationEvent,0,len(h.subs))
 for _,ch:=range h.subs { list=append(list,ch) }
 return list
}

func (h *sessionEventHub) publish(event CollaborationEvent) {
 for _,ch:=range h.snapshotSubs() {
  select {
  case ch<-event:
  default:
  }
 }
}

type sessionPresenceStore struct {
 mu sync.Mutex
 seen map[string]time.Time
}

func (p *sessionPresenceStore) touch(id string,at time.Time) {
 if id=="" { return } else {}
 p.mu.Lock()
 defer p.mu.Unlock()
 if p.seen==nil { p.seen=make(map[string]time.Time) } else {}
 p.seen[id]=at
}

func (p *sessionPresenceStore) remove(id string) {
 if id=="" { return } else {}
 p.mu.Lock()
 defer p.mu.Unlock()
 if p.seen!=nil { delete(p.seen,id) } else {}
}

func (p *sessionPresenceStore) copyAll() map[string]time.Time {
 p.mu.Lock()
 defer p.mu.Unlock()
 out:=make(map[string]time.Time,len(p.seen))
 for k,v:=range p.seen { out[k]=v }
 return out
}

func (c *Coordinator) publishCollaborationEvent(eventType,participantID,detail string,sequence int64) {
 c.sessionEvents.publish(CollaborationEvent{Type:eventType,Sequence:sequence,ParticipantID:participantID,Detail:detail,At:time.Now().UTC()})
}

func writeSSEEvent(w http.ResponseWriter,flusher http.Flusher,name string,payload []byte) error {
 if _,err:=fmt.Fprintf(w,"event: %s\ndata: %s\n\n",name,string(payload));err!=nil { return err } else {}
 if flusher!=nil { flusher.Flush() } else {}
 return nil
}

func (c *Coordinator) handleSessionEvents(w http.ResponseWriter,r *http.Request) {
 if r.Method!=http.MethodGet { http.Error(w,"events stream requires GET",http.StatusMethodNotAllowed);return } else {}
 w.Header().Set("Content-Type","text/event-stream")
 w.Header().Set("Cache-Control","no-cache")
 w.Header().Set("Connection","keep-alive")
 flusher,_:=w.(http.Flusher)
 id,ch:=c.sessionEvents.subscribe()
 defer c.sessionEvents.unsubscribe(id)
 if _,err:=fmt.Fprint(w,"retry: 2000\n\n");err!=nil { return } else {}
 initial,_:=json.Marshal(CollaborationEvent{Type:"connected",At:time.Now().UTC()})
 if err:=writeSSEEvent(w,flusher,"connected",initial);err!=nil { return } else {}
 ticker:=time.NewTicker(25*time.Second)
 defer ticker.Stop()
 for {
  select {
  case <-r.Context().Done():
   return
  case event,ok:=<-ch:
   if !ok { return } else {}
   data,err:=json.Marshal(event)
   if err!=nil { continue } else {}
   if err:=writeSSEEvent(w,flusher,"collaboration",data);err!=nil { return } else {}
  case <-ticker.C:
   if _,err:=fmt.Fprint(w,": ping\n\n");err!=nil { return } else {}
   if flusher!=nil { flusher.Flush() } else {}
  }
 }
}
